// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly limit applies from the month it took effect and never to a month before, open
//! or closed; a part-time contract's weekly scheduled minutes are its limit.

use console_attendance_adapter_postgres::GridQuery;
use console_attendance_application::CloseMonth;
use console_attendance_domain::records::RECOGNITION_RULE_VERSION;
use time::Date;
use time::macros::date;
use uuid::Uuid;

use super::close_snapshot::record_october;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, key};

/// Moves the month the weekly limit took effect, which the migration sets to the month it ran.
pub(crate) async fn weekly_limit_from(w: &World, month: Date) {
    sqlx::query(
        "UPDATE attendance_recognition_rules SET effective_month = $1 \
         WHERE rule_version = 'ATTENDANCE_RECOGNITION_V2'",
    )
    .bind(month)
    .execute(&w.owner)
    .await
    .unwrap();
}

async fn overtime(w: &World, who: usize, month: &str) -> u32 {
    let grid = w
        .store
        .month_grid(
            &w.hr(),
            GridQuery {
                month: month.into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    grid.rows
        .iter()
        .find(|r| r.employee_id == w.people[who])
        .unwrap()
        .totals
        .overtime_minutes
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_before_the_weekly_limit_took_effect_keeps_the_first_rule_open_or_closed(
    owner: sqlx::PgPool,
) {
    let w = scheduled(owner).await;
    // Every scheduled October day, and a sixth 8-hour day in the week of the 12th.
    record_october(&w).await;
    weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    assert_eq!(
        overtime(&w, 0, "2026-10").await,
        480,
        "October under the weekly limit"
    );

    // Shipped in November: October, never closed and paid by spreadsheet, keeps its figures.
    weekly_limit_from(&w, date!(2026 - 11 - 01)).await;
    assert_eq!(overtime(&w, 0, "2026-10").await, 0);
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    w.store.close_month(&w.hr(), close).await.unwrap();
    let (rule, frozen): (String, i64) = sqlx::query_as(
        "SELECT s.rule_version, sum(d.overtime + d.overtime_night)::bigint \
         FROM attendance_close_snapshots s JOIN attendance_close_snapshot_days d ON d.snapshot_id = s.id \
         WHERE s.month = DATE '2026-10-01' GROUP BY s.rule_version",
    )
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!((rule.as_str(), frozen), (RECOGNITION_RULE_VERSION, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_thirty_hour_part_time_contract_worked_for_thirty_five_hours_pays_five_as_overtime(
    owner: sqlx::PgPool,
) {
    let w = scheduled(owner).await;
    weekly_limit_from(&w, date!(2026 - 01 - 01)).await;
    sqlx::query(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, \
           pay_unit, weekly_minutes, created_by) \
         VALUES ($1, $2, $3, 'PART_TIME', DATE '2026-01-01', 12000, 'HOURLY', 1800, $4)",
    )
    .bind(w.org)
    .bind(w.people[0])
    .bind(Uuid::new_v4())
    .bind(w.admin)
    .execute(&w.owner)
    .await
    .unwrap();
    // Five scheduled days, each an hour short of the 09:00-18:00 shift: 7 hours worked.
    let monday = date!(2026 - 10 - 12);
    let cells = (0..5)
        .map(|i| cell(&w, 0, monday + time::Duration::days(i), "9:00-17:00"))
        .collect();
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    assert_eq!(overtime(&w, 0, "2026-10").await, 300);
    // A full-time colleague working the same week has none.
    let cells = (0..5)
        .map(|i| cell(&w, 1, monday + time::Duration::days(i), "9:00-17:00"))
        .collect();
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    assert_eq!(overtime(&w, 1, "2026-10").await, 0);
}
