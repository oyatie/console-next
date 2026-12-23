// SPDX-License-Identifier: LicenseRef-Proprietary
//! A read of what a close would snapshot neither waits on a close or an attendance write that
//! holds the month, nor makes one wait while the read is still open. Taking snapshots locks
//! their people in the order a change of many people does.

use console_attendance_adapter_postgres::{ensure_close_snapshots, preview_close_snapshots};
use console_platform_test_support::overlap::overlap;
use sqlx::{Postgres, Transaction};
use time::Date;
use time::macros::date;
use uuid::Uuid;

use super::close_snapshot::ensure;
use super::save::scheduled;
use super::support::World;

/// A transaction that gives up on any lock it cannot take at once.
async fn begin(w: &World) -> Transaction<'static, Postgres> {
    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query(
        "SELECT set_config('app.current_org', $1, true), set_config('lock_timeout', '200ms', true)",
    )
    .bind(w.org.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx
}

/// October closed by an earlier release: a close row and its lock, no snapshot.
async fn closed_without_snapshot(w: &World) -> (Date, Date) {
    let (october, last) = (date!(2026 - 10 - 01), date!(2026 - 10 - 31));
    let lock: Uuid = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
         VALUES ($1, 'payroll', $2, $3, 'attendance close 2026-10', $4) RETURNING id",
    )
    .bind(w.org)
    .bind(october)
    .bind(last)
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
    (october, last)
}

async fn current(w: &World, month: Date) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM attendance_close_snapshots WHERE month = $1 AND superseded_at IS NULL",
    )
    .bind(month)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_read_does_not_wait_on_a_close_holding_the_month(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    let (october, last) = closed_without_snapshot(&w).await;
    let mut close = begin(&w).await;
    ensure_close_snapshots(&mut close, w.org, october, last, w.admin)
        .await
        .unwrap();
    // The close has not committed: the read sees the month still to snapshot.
    let mut read = begin(&w).await;
    let preview = preview_close_snapshots(&mut read, w.org, october, last)
        .await
        .expect("the read must not wait on the close");
    assert_eq!(preview.months, [october]);
    read.rollback().await.unwrap();
    close.commit().await.unwrap();
    assert_eq!(current(&w, october).await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_does_not_wait_on_an_open_read(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    let (october, last) = closed_without_snapshot(&w).await;
    let mut read = begin(&w).await;
    let preview = preview_close_snapshots(&mut read, w.org, october, last)
        .await
        .unwrap();
    assert_eq!(preview.months, [october]);
    // The read stays open while the close takes the month and its snapshot.
    let mut close = begin(&w).await;
    ensure_close_snapshots(&mut close, w.org, october, last, w.admin)
        .await
        .expect("the close must not wait on the read");
    close.commit().await.unwrap();
    read.rollback().await.unwrap();
    assert_eq!(current(&w, october).await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_snapshot_and_a_change_of_many_people_both_finish(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    let (october, last) = closed_without_snapshot(&w).await;
    // The roster's order is the reverse of the ids'.
    sqlx::query(
        "UPDATE employees e SET employee_number = 'N-' || lpad(n.at::text, 4, '0') \
         FROM (SELECT id, row_number() OVER (ORDER BY id DESC) AS at FROM employees) n WHERE n.id = e.id",
    )
    .execute(&w.owner)
    .await
    .unwrap();
    let mut held = w.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees ORDER BY id LIMIT 1 FOR UPDATE")
        .execute(held.as_mut())
        .await
        .unwrap();
    let change = sqlx::query("SELECT 1 FROM employees ORDER BY id FOR UPDATE").execute(&w.owner);
    let beside = overlap(&w.owner, held, change, ensure(&w, october, last)).await;
    assert!(beside.overlapped);
    assert!(beside.first.unwrap().rows_affected() > 1);
    assert_eq!(current(&w, october).await, 1);
}

/// The snapshot of the later month refers to the person every change of many people locks first.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_snapshots_and_a_change_of_many_people_both_finish(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    let (september, october) = (date!(2026 - 09 - 01), date!(2026 - 10 - 01));
    let lowest = w.people.iter().min().unwrap();
    let (earlier, later) = if *lowest == w.people[2] {
        (0, 1)
    } else {
        (1, 0)
    };
    for (month, branch) in [(september, earlier), (october, later)] {
        sqlx::query(
            "INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) \
             VALUES ($1, $2, $3, '{}'::jsonb, $4)",
        )
        .bind(w.org)
        .bind(month)
        .bind(w.branches[branch])
        .bind(w.admin)
        .execute(&w.owner)
        .await
        .unwrap();
    }
    let mut held = w.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees WHERE id = $1 FOR UPDATE")
        .bind(w.people[2 * earlier])
        .execute(held.as_mut())
        .await
        .unwrap();
    let change = sqlx::query("SELECT 1 FROM employees ORDER BY id FOR UPDATE").execute(&w.owner);
    let snapshots = ensure(&w, september, date!(2026 - 10 - 31));
    let beside = overlap(&w.owner, held, snapshots, change).await;
    assert!(beside.overlapped);
    assert!(beside.second.unwrap().rows_affected() > 1);
    assert_eq!(
        (current(&w, september).await, current(&w, october).await),
        (1, 1)
    );
}
