// SPDX-License-Identifier: LicenseRef-Proprietary
//! A read of the close takes no row lock and writes nothing: it neither waits on a close nor
//! makes one wait, a read whose snapshot predates the close reports the run before it, and a
//! close right after a read reaches the read's verdict.
use super::pay_group::{JUNE, member, single_group_run};
use super::places::{
    entity, lock_period, materialise_for, preflight, read_tx, transfer, user, workplace,
};
use super::seed::{Fixture, attendance_row, seed_import};
use console_payroll_adapter_postgres::lifecycle::{
    ClosePreflight, LifecycleError, close_attendance_in_tx, close_preflight_in_tx,
};
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use time::macros::date;
use uuid::Uuid;

/// A pay-group run whose one member's June only a workplace close holds: its close passes and
/// locks June for the pay group, so a read before the close names that lock and one after does not.
async fn workplace_closed_june(pool: &PgPool) -> Fixture {
    let (f, le, site) = single_group_run(pool, "REGULAR").await;
    let person = member(pool, &f, "emp-1", (le, site)).await;
    let actor = user(pool, f.org).await;
    let snapshot: Uuid = sqlx::query_scalar(
        "WITH region AS (INSERT INTO regions (name, org_id) VALUES ('Region', $1) RETURNING id), \
         branch AS (INSERT INTO branches (region_id, name, org_id) SELECT id, 'Branch', $1 FROM region RETURNING id), \
         close AS (INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) \
           SELECT $1, $2, id, '{}'::jsonb, $3 FROM branch RETURNING id) \
         INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
         SELECT $1, id, $2, 1, 'ATTENDANCE_RECOGNITION_V2', false, $3 FROM close RETURNING id",
    )
    .bind(f.org)
    .bind(JUNE.0)
    .bind(actor)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO attendance_close_snapshot_days (org_id, snapshot_id, employee_id, work_date, day_kind, entry_kind, \
           scheduled_minutes, plain, night, overtime, overtime_night, holiday, holiday_night, holiday_overtime, \
           holiday_overtime_night, late_minutes, early_minutes, away_minutes, excess_open_minutes) \
         SELECT $1, $2, $3, d::date, 'WORK', 'TIMES', 480, 480, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 \
         FROM generate_series($4::date, $5::date, interval '1 day') d",
    )
    .bind(f.org)
    .bind(snapshot)
    .bind(person)
    .bind(JUNE.0)
    .bind(JUNE.1)
    .execute(pool)
    .await
    .unwrap();
    materialise_for(pool, &f, JUNE).await;
    f
}

fn lock_note(verdict: &ClosePreflight) -> (bool, Option<String>) {
    let lock = verdict
        .checks
        .iter()
        .find(|c| c.key == "period_lock")
        .unwrap();
    (verdict.can_close, lock.note.clone())
}

fn checks(verdict: &ClosePreflight) -> Value {
    serde_json::to_value(&verdict.checks).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_read_and_a_close_never_wait_on_each_other(pool: PgPool) {
    let f = workplace_closed_june(&pool).await;
    let before = (true, Some("pay_group_lock_at_close".to_owned()));
    // A read whose snapshot is taken before the close, and held open across it.
    let mut early = read_tx(&pool).await;
    let verdict = close_preflight_in_tx(&mut early, f.run)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(lock_note(&verdict), before);
    // The open read does not hold the close up.
    let actor = user(&pool, f.org).await;
    let mut closing = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '2s'")
        .execute(closing.as_mut())
        .await
        .unwrap();
    close_attendance_in_tx(&mut closing, f.run, actor, OffsetDateTime::now_utc())
        .await
        .unwrap();
    // A read while the close holds the run answers within its lock timeout, on the run as
    // committed.
    assert_eq!(lock_note(&preflight(&pool, &f).await), before);
    closing.commit().await.unwrap();
    // The early read may report the run before the close: its snapshot predates it.
    let verdict = close_preflight_in_tx(&mut early, f.run)
        .await
        .unwrap()
        .unwrap();
    early.commit().await.unwrap();
    assert_eq!(lock_note(&verdict), before);
    // A read after the close sees the lock the close made.
    assert_eq!(lock_note(&preflight(&pool, &f).await), (true, None));
}

/// People changed since the roster was last written: a joiner with no line yet and a member
/// moved to another legal entity before the period, both without attendance. The read judges
/// the roster the close would write, so the close's refusal and the reads on either side of it
/// give the same checks: the moved member is no longer counted, the joiner is counted without
/// a fix-link, and the saved line without attendance is the one fix-link.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_refused_close_and_the_reads_either_side_of_it_agree(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    member(&pool, &f, "emp-a", (le, site)).await;
    seed_import(
        &pool,
        f.org,
        "APPLIED",
        "CANDIDATE",
        JUNE,
        "emp-a",
        attendance_row(),
    )
    .await;
    member(&pool, &f, "no-time", (le, site)).await;
    let moved = member(&pool, &f, "moved", (le, site)).await;
    assert_eq!(materialise_for(&pool, &f, JUNE).await, 3);
    let other = entity(&pool, f.org).await;
    let elsewhere = workplace(&pool, f.org, other).await;
    transfer(
        &pool,
        f.org,
        moved,
        (other, elsewhere),
        date!(2026 - 05 - 01),
    )
    .await;
    member(&pool, &f, "joiner", (le, site)).await;
    lock_period(&pool, f.org, JUNE).await;
    let no_time: Uuid = sqlx::query_scalar(
        "SELECT id FROM payroll_draft_lines WHERE run_id = $1 AND employee_source_key = 'no-time'",
    )
    .bind(f.run)
    .fetch_one(&pool)
    .await
    .unwrap();

    let read = preflight(&pool, &f).await;
    let actor = user(&pool, f.org).await;
    let mut tx = pool.begin().await.unwrap();
    let refused = close_attendance_in_tx(&mut tx, f.run, actor, OffsetDateTime::now_utc()).await;
    tx.rollback().await.unwrap();
    let Err(LifecycleError::PreflightBlocked(closed)) = refused else {
        panic!("the close must be refused: {refused:?}");
    };
    let after = preflight(&pool, &f).await;
    assert_eq!(
        (checks(&closed), checks(&after)),
        (checks(&read), checks(&read))
    );
    assert_eq!(
        (
            read.checks[0].note.as_deref(),
            read.checks[0].blocking_refs.clone()
        ),
        (Some("attendance_missing:2"), vec![no_time])
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_right_after_a_read_attests_the_reads_checks(pool: PgPool) {
    let f = workplace_closed_june(&pool).await;
    let read = preflight(&pool, &f).await;
    let actor = user(&pool, f.org).await;
    let mut tx = pool.begin().await.unwrap();
    let receipt = close_attendance_in_tx(&mut tx, f.run, actor, OffsetDateTime::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(receipt["checks"], checks(&read));
}
