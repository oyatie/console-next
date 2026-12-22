// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two requests made to overlap: each step waits until PostgreSQL shows the lock wait before
//! it, never for a time.
use std::{cell::Cell, future::Future, time::Duration};

use sqlx::{PgPool, Postgres, Transaction};

/// Two requests that ran beside each other.
pub struct Overlap<A, B> {
    pub first: A,
    pub second: B,
    /// `first` was waiting for a lock when `second` started. A test whose point is the overlap
    /// asserts it: requests that ran one after the other prove nothing about their locks.
    pub overlapped: bool,
    /// `second` finished while `held` still had its locks.
    pub meanwhile: bool,
}

/// Runs `first` against the locks `held` has, starts `second` once `first` waits for a lock or
/// has finished, and lets `held` go once `second` waits or has finished too.
pub async fn overlap<A, B>(
    pool: &PgPool,
    held: Transaction<'_, Postgres>,
    first: impl Future<Output = A>,
    second: impl Future<Output = B>,
) -> Overlap<A, B> {
    let (first_done, second_done) = (Cell::new(false), Cell::new(false));
    let overlapped = Cell::new(false);
    let first = async {
        let result = first.await;
        first_done.set(true);
        result
    };
    let second = async {
        settled(pool, &[&first_done]).await;
        overlapped.set(!first_done.get());
        let result = second.await;
        second_done.set(true);
        result
    };
    let release = async {
        settled(pool, &[&first_done]).await;
        settled(pool, &[&first_done, &second_done]).await;
        let finished = second_done.get();
        held.commit().await.unwrap();
        finished
    };
    let (first, second, meanwhile) = tokio::join!(first, second, release);
    Overlap {
        first,
        second,
        overlapped: overlapped.get(),
        meanwhile,
    }
}

/// Returns once every request not yet `done` waits for a lock in this test's database.
async fn settled(pool: &PgPool, done: &[&Cell<bool>]) {
    let seen = async {
        while sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap()
            < i64::try_from(done.iter().filter(|done| !done.get()).count()).unwrap()
        {}
    };
    tokio::time::timeout(Duration::from_secs(30), seen)
        .await
        .expect("each request finishes or waits for a lock");
}
