// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month close freezes each person's days in minutes by category, under the weekly limit;
//! a month closed before snapshots existed is snapshotted later under the rule it closed under.

use console_attendance_adapter_postgres::{
    GridQuery, ensure_close_snapshots, preview_close_snapshots,
};
use console_attendance_application::CloseMonth;
use console_attendance_application::records::CellInput;
use console_attendance_domain::records::{RECOGNITION_RULE_V2, RECOGNITION_RULE_VERSION};
use console_attendance_domain::schedule::DayKind;
use time::macros::date;
use time::{Date, Duration};
use uuid::Uuid;

use super::recognition_rule::weekly_limit_from;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, key, today};

const SATURDAY: Date = date!(2026 - 10 - 17);

/// Every scheduled day of October for the two Pyeongtaek people as scheduled, and person 0
/// also on Saturday the 17th, 09:00-17:00: a 48-hour week with no day past 8 hours.
pub(super) async fn record_october(w: &World) {
    record_month(w, "2026-10", vec![cell(w, 0, SATURDAY, "9:00-17:00")]).await;
}

/// Every scheduled day of `month` that is over for the two Pyeongtaek people as scheduled, and `more`.
pub(super) async fn record_month(w: &World, month: &str, more: Vec<CellInput>) {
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
    let mut cells = more;
    for row in grid.rows.iter().filter(|r| r.employee_id != w.people[2]) {
        let who = w.people.iter().position(|p| *p == row.employee_id).unwrap();
        let over = row.cells.iter().filter(|c| c.date < today());
        for c in over.filter(|c| c.plan_kind == DayKind::Work) {
            cells.push(cell(w, who, c.date, "="));
        }
    }
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
}

/// (generation, rule, backfill, superseded) of every snapshot of the month, oldest first.
pub(super) async fn snapshots(w: &World, month: Date) -> Vec<(i32, String, bool, bool)> {
    sqlx::query_as(
        "SELECT generation, rule_version, backfill, superseded_at IS NOT NULL FROM attendance_close_snapshots \
         WHERE month = $1 ORDER BY generation",
    )
    .bind(month)
    .fetch_all(&w.owner)
    .await
    .unwrap()
}

/// (plain + night, overtime of every kind) of one person-day in the current snapshot.
pub(super) async fn day(w: &World, who: usize, d: Date) -> (i32, i32) {
    sqlx::query_as(
        "SELECT plain + night, overtime + overtime_night + holiday_overtime + holiday_overtime_night \
         FROM attendance_close_snapshot_days sd JOIN attendance_close_snapshots s ON s.id = sd.snapshot_id \
         WHERE s.superseded_at IS NULL AND sd.employee_id = $1 AND sd.work_date = $2",
    )
    .bind(w.people[who])
    .bind(d)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

async fn october_grid(w: &World) -> console_attendance_application::records_read::MonthGrid {
    w.store
        .month_grid(
            &w.hr(),
            GridQuery {
                month: "2026-10".into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap()
}

pub(super) async fn ensure(w: &World, first: Date, last: Date) {
    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    ensure_close_snapshots(&mut tx, w.org, first, last, w.admin)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// The months a payroll close would snapshot, as a read works them out without writing.
pub(super) async fn pending(w: &World, first: Date, last: Date) -> Vec<Date> {
    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let preview = preview_close_snapshots(&mut tx, w.org, first, last)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    preview.months
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_freezes_the_month_and_a_forty_eight_hour_week_pays_its_sixth_day_as_overtime(
    owner: sqlx::PgPool,
) {
    let w = scheduled(owner).await;
    weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    record_october(&w).await;
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &close).await.unwrap();
    assert!(preflight.can_close, "{:?}", preflight.checks);
    w.store.close_month(&w.hr(), close).await.unwrap();

    let october = date!(2026 - 10 - 01);
    assert_eq!(
        snapshots(&w, october).await,
        [(1, RECOGNITION_RULE_V2.to_owned(), false, false)]
    );
    // Monday to Friday stay regular; Saturday's 8 hours are past the week's 40.
    assert_eq!(day(&w, 0, date!(2026 - 10 - 16)).await, (480, 0));
    assert_eq!(day(&w, 0, SATURDAY).await, (0, 480));
    // A workplace close holds only the people placed there.
    let seoul: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attendance_close_snapshot_days WHERE employee_id = $1",
    )
    .bind(w.people[2])
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(seoul, 0);

    // The grid shows what the close froze.
    let grid = w
        .store
        .month_grid(
            &w.hr(),
            GridQuery {
                month: "2026-10".into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    for who in [0, 1] {
        let row = grid
            .rows
            .iter()
            .find(|r| r.employee_id == w.people[who])
            .unwrap();
        let frozen: (i64, i64, i64) = sqlx::query_as(
            "SELECT sum(overtime + overtime_night + holiday_overtime + holiday_overtime_night)::bigint, \
                    sum(night + overtime_night + holiday_night + holiday_overtime_night)::bigint, \
                    sum(scheduled_minutes)::bigint \
             FROM attendance_close_snapshot_days WHERE employee_id = $1",
        )
        .bind(w.people[who])
        .fetch_one(&w.owner)
        .await
        .unwrap();
        assert_eq!(
            frozen,
            (
                i64::from(row.totals.overtime_minutes),
                i64::from(row.totals.night_minutes),
                i64::from(row.totals.planned_minutes)
            ),
            "person {who}"
        );
    }
    let person = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    assert_eq!(person.totals.overtime_minutes, 480);

    // Payroll asking again changes nothing: the snapshot is current.
    ensure(&w, october, date!(2026 - 10 - 31)).await;
    assert_eq!(snapshots(&w, october).await.len(), 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_closed_before_snapshots_keeps_the_first_rule_when_payroll_snapshots_it(
    owner: sqlx::PgPool,
) {
    let w = scheduled(owner).await;
    // The weekly limit is in effect for October: the close alone keeps it on the first rule.
    weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    record_october(&w).await;
    // Closed by an earlier release: a close row and its lock, no snapshot.
    let october = date!(2026 - 10 - 01);
    let lock: Uuid = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
         VALUES ($1, 'payroll', DATE '2026-10-01', DATE '2026-10-31', 'attendance close 2026-10', $2) RETURNING id",
    )
    .bind(w.org)
    .bind(w.admin)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by, period_lock_id) \
         VALUES ($1, $2, NULL, '{}'::jsonb, $3, $4)",
    )
    .bind(w.org)
    .bind(october)
    .bind(w.admin)
    .bind(lock)
    .execute(&w.owner)
    .await
    .unwrap();
    let before = october_grid(&w).await;
    let row = before
        .rows
        .iter()
        .find(|r| r.employee_id == w.people[0])
        .unwrap();
    assert_eq!(
        row.totals.overtime_minutes, 0,
        "the first rule has no weekly limit"
    );

    // A read works out the month's snapshot without taking it; payroll's close takes it.
    let last = october + Duration::days(30);
    assert_eq!(pending(&w, october, last).await, [october]);
    assert_eq!(snapshots(&w, october).await, []);
    ensure(&w, october, last).await;
    assert_eq!(
        snapshots(&w, october).await,
        [(1, RECOGNITION_RULE_VERSION.to_owned(), true, false)]
    );
    assert_eq!(pending(&w, october, last).await, []);
    assert_eq!(day(&w, 0, SATURDAY).await, (480, 0));
    let after = october_grid(&w).await;
    let row = after
        .rows
        .iter()
        .find(|r| r.employee_id == w.people[0])
        .unwrap();
    assert_eq!(
        row.totals.overtime_minutes, 0,
        "a backfill never moves a closed month to the new rule"
    );
}
