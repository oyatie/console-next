//! A write into a reopened month orders against an in-flight re-lock: it waits for
//! the payroll lock key and then sees the month closed (att-closed-month-unlock). A window that
//! ends by the clock writes nothing, so payroll's snapshot orders against the write itself.

use console_attendance_application::CloseMonth;
use console_attendance_domain::schedule::Level;
use console_platform_test_support::overlap::overlap;
use serde_json::json;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::close_snapshot::{ensure, record_october};
use super::closed_month::{DAY, cells_refused, lock_september, unlock};
use super::save::{cell, save, scheduled};
use super::support::{World, assign, code, key, office, seed};

/// A re-lock that holds the payroll key and has written its row, uncommitted.
async fn relock_in_flight(w: &World) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut relock = w.owner.begin().await.unwrap();
    console_platform_db::lock_period_lock_key(
        &mut relock,
        console_platform_db::PeriodLockDomain::Payroll,
        w.org,
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, 'payroll', DATE '2026-09-01', DATE '2026-09-30', 'relock')",
    )
    .bind(w.org)
    .execute(&mut *relock)
    .await
    .unwrap();
    relock
}

/// Until PostgreSQL shows a session waiting on an advisory lock.
pub(super) async fn until_waiting(w: &World, lock: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_locks WHERE locktype = $1 AND NOT granted \
             AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
        )
        .bind(lock)
        .fetch_one(&w.owner)
        .await
        .unwrap();
        if waiting > 0 {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "nobody waits for a lock of the kind {lock}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

async fn reopened_september(w: &World) {
    let lock = lock_september(w).await;
    sqlx::query("INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) VALUES ($1, '2026-09-01', '{}', $2, $3)")
        .bind(w.org).bind(w.admin).bind(lock).execute(&w.owner).await.unwrap();
    unlock(w, lock, OffsetDateTime::now_utc() + Duration::hours(1)).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_write_into_a_reopened_month_orders_against_the_relock(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    reopened_september(&w).await;
    let relock = relock_in_flight(&w).await;
    let (store, hr, c) = (w.store.clone(), w.hr(), cell(&w, 0, DAY, "9-18"));
    let write = tokio::spawn(async move { store.save_entries(&hr, &key(), save(vec![c])).await });
    until_waiting(&w, "advisory").await;
    assert!(!write.is_finished());
    relock.commit().await.unwrap();
    assert_eq!(
        cells_refused(write.await.unwrap()),
        vec!["entry_month_closed"],
        "the write ordered after the re-lock sees the month closed"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_schedule_into_a_reopened_month_orders_against_the_relock(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    let (pattern, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("야간"))
        .await
        .unwrap();
    reopened_september(&w).await;
    let relock = relock_in_flight(&w).await;
    let (store, hr, workplace) = (w.store.clone(), w.hr(), w.workplaces[0]);
    let write = tokio::spawn(async move {
        store
            .assign_schedule(
                &hr,
                &key(),
                assign(Level::Workplace, workplace, pattern.id, DAY),
            )
            .await
    });
    until_waiting(&w, "advisory").await;
    assert!(!write.is_finished());
    relock.commit().await.unwrap();
    assert_eq!(code(write.await.unwrap()), "schedule_month_closed");
}

/// Ends the reopened window now, as the clock does.
async fn end_window(w: &World) {
    let ended = "UPDATE period_locks SET relock_at = clock_timestamp()";
    seed(&w.owner, ended.into()).await;
}

/// Half days of four hours, and a hold on them: a change that refers to them stops there, with the payroll key taken.
async fn half_days_held(w: &World) -> (Uuid, sqlx::Transaction<'static, sqlx::Postgres>) {
    let half = json!({"kind": "WORK", "shift": {"start": 540, "end": 810, "breaks": [{"start": 660, "end": 690}]}});
    let mut half_days = office("half days");
    half_days.days = Some(
        json!([half, half, half, half, half, {"kind": "REST_DAY"}, {"kind": "WEEKLY_HOLIDAY"}]),
    );
    let (pattern, _) = w
        .store
        .create_pattern(&w.hr(), &key(), half_days)
        .await
        .unwrap();
    let mut held = w.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM attendance_work_patterns WHERE id = $1 FOR UPDATE")
        .bind(pattern.id)
        .execute(held.as_mut())
        .await
        .unwrap();
    (pattern.id, held)
}

/// What person 0 was to work on `day`, as payroll reads it.
async fn scheduled_minutes(w: &World, day: Date) -> i32 {
    sqlx::query_scalar(
        "SELECT d.scheduled_minutes FROM attendance_close_snapshot_days d \
         JOIN attendance_close_snapshots s ON s.id = d.snapshot_id \
         WHERE s.superseded_at IS NULL AND d.employee_id = $1 AND d.work_date = $2",
    )
    .bind(w.people[0])
    .bind(day)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

/// A schedule changes while October is closed, for the company or for the workplace of the change.
async fn close_beside_a_change(owner: sqlx::PgPool, workplace: bool) {
    let w = scheduled(owner).await;
    record_october(&w).await;
    // The one person without a schedule would hold the close.
    let later = format!(
        "UPDATE employees SET hire_on = '2026-11-01' WHERE id = '{}'",
        w.people[2]
    );
    seed(&w.owner, later).await;
    let (half_days, held) = half_days_held(&w).await;
    let (hr, key, thursday) = (w.hr(), key(), date!(2026 - 10 - 15));
    let change = assign(Level::Person, w.people[0], half_days, thursday);
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: workplace.then_some(w.branches[0]),
        attest: true,
    };
    let change = w.store.assign_schedule(&hr, &key, change);
    let beside = overlap(&w.owner, held, change, w.store.close_month(&hr, close)).await;
    assert!(beside.overlapped);
    beside.first.expect("the month was open");
    beside.second.expect("nothing stands in the way");
    assert_eq!(scheduled_minutes(&w, thursday).await, 240);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_judges_the_schedule_it_waited_for(owner: sqlx::PgPool) {
    close_beside_a_change(owner, false).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_close_of_a_workplace_judges_the_schedule_it_waited_for(owner: sqlx::PgPool) {
    close_beside_a_change(owner, true).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_snapshot_waits_for_a_schedule_still_being_written(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    reopened_september(&w).await;
    let (half_days, held) = half_days_held(&w).await;
    let (hr, key) = (w.hr(), key());
    let half_day = assign(Level::Person, w.people[0], half_days, DAY);
    let change = w.store.assign_schedule(&hr, &key, half_day);
    let payroll = async {
        end_window(&w).await;
        ensure(&w, date!(2026 - 09 - 01), date!(2026 - 09 - 30)).await;
    };
    let beside = overlap(&w.owner, held, change, payroll).await;
    assert!(beside.overlapped);
    beside.first.expect("the change began in the window");
    assert_eq!(
        scheduled_minutes(&w, DAY).await,
        240,
        "payroll reads the schedule that was committed"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_save_the_window_ends_on_is_refused_as_a_closed_month(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    reopened_september(&w).await;
    let (hr, key) = (w.hr(), key());
    // Stops the save where it refers to its author, after it found the month open.
    let mut held = w.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE")
        .bind(hr.user_id)
        .execute(held.as_mut())
        .await
        .unwrap();
    let write = w
        .store
        .save_entries(&hr, &key, save(vec![cell(&w, 0, DAY, "9-18")]));
    let beside = overlap(&w.owner, held, write, end_window(&w)).await;
    assert!(beside.overlapped && beside.meanwhile);
    assert_eq!(code(beside.first), "entry_month_closed");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_schedule_that_gets_the_key_after_the_window_is_refused(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    let (pattern, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("late"))
        .await
        .unwrap();
    reopened_september(&w).await;
    let mut held = w.owner.begin().await.unwrap();
    console_platform_db::lock_period_lock_key(
        &mut held,
        console_platform_db::PeriodLockDomain::Payroll,
        w.org,
    )
    .await
    .unwrap();
    let (hr, key) = (w.hr(), key());
    let late = assign(Level::Workplace, w.workplaces[0], pattern.id, DAY);
    let change = w.store.assign_schedule(&hr, &key, late);
    let beside = overlap(&w.owner, held, change, end_window(&w)).await;
    assert!(beside.overlapped);
    assert_eq!(code(beside.first), "schedule_month_closed");
}
