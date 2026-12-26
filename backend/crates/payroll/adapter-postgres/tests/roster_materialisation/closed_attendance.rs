// SPDX-License-Identifier: LicenseRef-Proprietary
//! Closed attendance is a pay-group run's attendance material: a person every day of whose
//! attendance period a current close snapshot holds passes the close with no import, and
//! the line carries the closed minutes. A pay period over two months is locked by the two
//! months' locks between them.
use crate::pay_group::{JUNE, member, single_group_run};
use crate::places::*;
use crate::seed::*;
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

#[path = "closed_attendance_close.rs"]
mod close;
#[path = "closed_attendance_dropped.rs"]
mod dropped;
#[path = "closed_attendance_source.rs"]
mod source;
#[path = "closed_attendance_upload_order.rs"]
mod upload_order;

/// Regular, overtime, night, holiday and holiday-overtime minutes of a line, and their snapshots.
type LineMinutes = (
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<Vec<Uuid>>,
);

/// An org-wide close of `month` with its lock, and one current snapshot of it; returns the snapshot.
async fn closed_month(pool: &PgPool, org: Uuid, month: Date, last: Date) -> Uuid {
    let actor = user(pool, org).await;
    let lock: Uuid = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id,domain,period_start,period_end,reason,locked_by) \
         VALUES ($1,'payroll',$2,$3,'attendance close',$4) RETURNING id",
    )
    .bind(org)
    .bind(month)
    .bind(last)
    .bind(actor)
    .fetch_one(pool)
    .await
    .unwrap();
    let close: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_month_closes (org_id,month,branch_id,checks,attested_by,period_lock_id) \
         VALUES ($1,$2,NULL,'{}'::jsonb,$3,$4) RETURNING id",
    )
    .bind(org).bind(month).bind(actor).bind(lock)
    .fetch_one(pool).await.unwrap();
    sqlx::query_scalar(
        "INSERT INTO attendance_close_snapshots (org_id,close_id,month,generation,rule_version,backfill,taken_by) \
         VALUES ($1,$2,$3,1,'ATTENDANCE_RECOGNITION_V2',false,$4) RETURNING id",
    )
    .bind(org).bind(close).bind(month).bind(actor)
    .fetch_one(pool).await.unwrap()
}

/// Weekdays 8 hours regular, weekends nothing, for every day of `from..=to`.
async fn closed_days(
    pool: &PgPool,
    org: Uuid,
    snapshot: Uuid,
    employee: Uuid,
    (from, to): (Date, Date),
) {
    sqlx::query(
        "INSERT INTO attendance_close_snapshot_days (org_id,snapshot_id,employee_id,work_date,day_kind,entry_kind,scheduled_minutes, \
           plain,night,overtime,overtime_night,holiday,holiday_night,holiday_overtime,holiday_overtime_night, \
           late_minutes,early_minutes,away_minutes,excess_open_minutes) \
         SELECT $1,$2,$3,d::date,CASE WHEN extract(isodow FROM d) < 6 THEN 'WORK' ELSE 'REST_DAY' END, \
           CASE WHEN m > 0 THEN 'TIMES' END,m,m,0,0,0,0,0,0,0,0,0,0,0 \
         FROM generate_series($4::date,$5::date,interval '1 day') d \
         CROSS JOIN LATERAL (SELECT CASE WHEN extract(isodow FROM d) < 6 THEN 480 ELSE 0 END AS m) x",
    )
    .bind(org).bind(snapshot).bind(employee).bind(from).bind(to)
    .execute(pool).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn closed_attendance_passes_the_close_and_its_minutes_reach_the_line(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let whole = member(&pool, &f, "emp-1", (le, site)).await;
    let short = member(&pool, &f, "emp-2", (le, site)).await;
    materialise_for(&pool, &f, JUNE).await;
    let snapshot = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    let attendance = |verdict: &console_payroll_adapter_postgres::lifecycle::ClosePreflight| {
        (
            verdict.checks[0].key,
            verdict.checks[0].ok,
            verdict.checks[0].blocking_refs.len(),
        )
    };
    // The lock alone is no attendance: nobody has a closed day yet.
    assert_eq!(
        attendance(&preflight(&pool, &f).await),
        ("attendance_material", false, 2)
    );

    closed_days(&pool, f.org, snapshot, whole, JUNE).await;
    // A day of overtime, half of it at night.
    sqlx::query("UPDATE attendance_close_snapshot_days SET overtime = 60, overtime_night = 60 WHERE employee_id = $1 AND work_date = $2")
        .bind(whole).bind(date!(2026 - 06 - 02)).execute(&pool).await.unwrap();
    // The other person's last day is not held by any snapshot.
    closed_days(
        &pool,
        f.org,
        snapshot,
        short,
        (JUNE.0, date!(2026 - 06 - 29)),
    )
    .await;
    let blocked = preflight(&pool, &f).await;
    let short_line: Uuid = sqlx::query_scalar(
        "SELECT id FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(f.run)
    .bind(short)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (
            blocked.checks[0].ok,
            blocked.checks[0].blocking_refs.clone()
        ),
        (false, vec![short_line])
    );

    closed_days(
        &pool,
        f.org,
        snapshot,
        short,
        (date!(2026 - 06 - 30), JUNE.1),
    )
    .await;
    let verdict = preflight(&pool, &f).await;
    assert!(verdict.can_close, "{:?}", verdict.checks);
    assert_eq!(close(&pool, &f).await, Ok(()));
    let minutes: LineMinutes = sqlx::query_as(
        "SELECT regular_minutes, overtime_minutes, night_minutes, holiday_minutes, holiday_overtime_minutes, attendance_snapshot_ids \
         FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(f.run).bind(whole).fetch_one(&pool).await.unwrap();
    // June 2026 has 22 weekdays.
    assert_eq!(
        minutes,
        (
            Some(22 * 480),
            Some(120),
            Some(60),
            Some(0),
            Some(0),
            Some(vec![snapshot])
        )
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_superseded_snapshot_is_not_closed_attendance(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "emp-1", (le, site)).await;
    materialise_for(&pool, &f, JUNE).await;
    let snapshot = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(&pool, f.org, snapshot, person, JUNE).await;
    sqlx::query("UPDATE attendance_close_snapshots SET superseded_at = now() WHERE id = $1")
        .bind(snapshot)
        .execute(&pool)
        .await
        .unwrap();
    let verdict = preflight(&pool, &f).await;
    assert_eq!(
        (verdict.checks[0].key, verdict.checks[0].ok),
        ("attendance_material", false)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pay_period_over_two_months_is_locked_by_both_months_locks(pool: PgPool) {
    let org = seed_org_and_run(&pool).await.org;
    let le = entity(&pool, org).await;
    let group = pay_group(&pool, org, le, crate::pay_group::MONTHLY).await;
    let f = group_run(
        &pool,
        org,
        group,
        "REGULAR",
        (date!(2026 - 05 - 16), date!(2026 - 06 - 15)),
    )
    .await;
    let lock = |verdict: &console_payroll_adapter_postgres::lifecycle::ClosePreflight| {
        verdict
            .checks
            .iter()
            .find(|c| c.key == "period_lock")
            .map(|c| c.ok)
    };
    lock_period(&pool, org, (date!(2026 - 05 - 01), date!(2026 - 05 - 31))).await;
    assert_eq!(
        lock(&preflight(&pool, &f).await),
        Some(false),
        "May alone leaves June 1-15 open"
    );
    lock_period(&pool, org, JUNE).await;
    assert_eq!(lock(&preflight(&pool, &f).await), Some(true));
}
