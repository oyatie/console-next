// SPDX-License-Identifier: LicenseRef-Proprietary
//! A line's time has one meaning and one source: closed attendance, when current snapshots
//! hold the whole attendance period, wins over imported cells, and the line names it.
use super::{closed_days, closed_month};
use crate::pay_group::{JUNE, member, single_group_run};
use crate::places::*;
use crate::seed::*;
use sqlx::PgPool;
use time::macros::date;
use uuid::Uuid;

/// Time of one person's line: work days, the four categories, holiday overtime, and the source.
type LineTime = (
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

async fn line_time(pool: &PgPool, run: Uuid, employee: Uuid) -> LineTime {
    sqlx::query_as(
        "SELECT work_days_exact::text, regular_minutes, overtime_minutes, night_minutes, holiday_minutes, \
                holiday_overtime_minutes, time_source \
         FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn closed_attendance_wins_over_imported_cells_and_names_its_source(pool: PgPool) {
    use crate::exact_time::{OVERTIME, REGULAR};
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let both = member(&pool, &f, "emp-1", (le, site)).await;
    let imported = member(&pool, &f, "emp-2", (le, site)).await;
    let partly = member(&pool, &f, "emp-3", (le, site)).await;
    for (key, regular, overtime) in [
        ("emp-1", "100", "3"),
        ("emp-2", "8:30", ".5"),
        ("emp-3", "160", "2"),
    ] {
        let row = serde_json::json!({ REGULAR: regular, OVERTIME: overtime });
        seed_import(&pool, f.org, "APPLIED", "CANDIDATE", JUNE, key, row).await;
    }
    let snapshot = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(&pool, f.org, snapshot, both, JUNE).await;
    // Closed for half the month only: the close takes the import, and so does the line.
    closed_days(
        &pool,
        f.org,
        snapshot,
        partly,
        (JUNE.0, date!(2026 - 06 - 15)),
    )
    .await;
    // A worked rest day: 8 hours of holiday work, 2 more past 8 hours, one of them at night.
    sqlx::query(
        "UPDATE attendance_close_snapshot_days SET holiday = 480, holiday_overtime = 60, holiday_overtime_night = 60 \
         WHERE employee_id = $1 AND work_date = $2",
    )
    .bind(both)
    .bind(date!(2026 - 06 - 06))
    .execute(&pool)
    .await
    .unwrap();
    materialise_for(&pool, &f, JUNE).await;

    // Holiday is all holiday work, its past-8-hours part beside it; night overlaps.
    assert_eq!(
        line_time(&pool, f.run, both).await,
        (
            Some("23.000000".into()),
            Some(22 * 480),
            Some(0),
            Some(60),
            Some(600),
            Some(120),
            Some("CLOSED_ATTENDANCE".into())
        )
    );
    assert_eq!(
        line_time(&pool, f.run, imported).await,
        (
            Some("0.000000".into()),
            Some(510),
            Some(30),
            Some(0),
            Some(0),
            None,
            Some("IMPORT".into())
        )
    );
    assert_eq!(
        line_time(&pool, f.run, partly).await,
        (
            Some("0.000000".into()),
            Some(160 * 60),
            Some(120),
            Some(0),
            Some(0),
            None,
            Some("IMPORT".into())
        )
    );
    let detail = {
        let mut tx = pool.begin().await.unwrap();
        console_payroll_adapter_postgres::get_run_in_tx(&mut tx, f.run, None, None)
            .await
            .unwrap()
            .unwrap()
    };
    let mut named: Vec<_> = detail
        .lines
        .iter()
        .map(|line| {
            (
                line.employee_id,
                line.time_source.as_str(),
                line.overtime_minutes,
            )
        })
        .collect();
    named.sort();
    let mut expected = vec![
        (Some(both), "CLOSED_ATTENDANCE", Some(0)),
        (Some(imported), "IMPORT", Some(30)),
        (Some(partly), "IMPORT", Some(120)),
    ];
    expected.sort();
    assert_eq!(named, expected);

    // The previous release rewrites the line from the imported cells alone: the line stops
    // claiming closed attendance, and its closed-only figures go with it.
    sqlx::query(
        "UPDATE payroll_draft_lines SET regular_hours = 100, overtime_hours = 3, work_days = 0 \
         WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(f.run)
    .bind(both)
    .execute(&pool)
    .await
    .unwrap();
    let after: (Option<String>, Option<i64>, Option<Vec<Uuid>>, Option<i64>) = sqlx::query_as(
        "SELECT time_source, holiday_overtime_minutes, attendance_snapshot_ids, regular_minutes \
         FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(f.run)
    .bind(both)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after, (None, None, None, None));
}
