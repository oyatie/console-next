// SPDX-License-Identifier: LicenseRef-Proprietary
//! A read that takes a month's snapshot while the close takes the same one waits for the close
//! and then reads the close's: it neither fails nor keeps a second.

use console_attendance_adapter_postgres::{ensure_close_snapshots, preview_close_snapshots};
use sqlx::{Postgres, Transaction};
use time::Date;
use time::macros::date;
use uuid::Uuid;

use super::save::scheduled;
use super::support::World;

async fn begin(w: &World) -> Transaction<'static, Postgres> {
    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_read_racing_the_close_for_a_snapshot_reads_the_close_s(owner: sqlx::PgPool) {
    let w = scheduled(owner).await;
    let (october, last) = (date!(2026 - 10 - 01), date!(2026 - 10 - 31));
    // Closed by an earlier release: a close row and its lock, no snapshot.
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

    let mut close = begin(&w).await;
    ensure_close_snapshots(&mut close, w.org, october, last, w.admin)
        .await
        .unwrap();
    let mut read = begin(&w).await;
    let commit_once_the_read_waits = async {
        for _ in 0..500 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&w.owner)
            .await
            .unwrap();
            if waiting > 0 {
                return close.commit().await.unwrap();
            }
            sqlx::query("SELECT pg_sleep(0.02)")
                .execute(&w.owner)
                .await
                .unwrap();
        }
        panic!("the read never waited on the close's snapshot");
    };
    let (taken, ()) = tokio::join!(
        preview_close_snapshots(&mut read, w.org, october, last, w.admin),
        commit_once_the_read_waits
    );
    assert_eq!(taken.unwrap(), Vec::<Date>::new());
    read.rollback().await.unwrap();
    let current: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attendance_close_snapshots WHERE month = $1 AND superseded_at IS NULL",
    )
    .bind(october)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(current, 1);
}
