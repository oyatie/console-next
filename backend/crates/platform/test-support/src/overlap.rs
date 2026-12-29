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
    mut held: Transaction<'_, Postgres>,
    first: impl Future<Output = A>,
    second: impl Future<Output = B>,
) -> Overlap<A, B> {
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(held.as_mut())
        .await
        .unwrap();
    let (first_done, second_done) = (Cell::new(false), Cell::new(false));
    let overlapped = Cell::new(false);
    let first = async {
        let result = first.await;
        first_done.set(true);
        result
    };
    let second = async {
        settled(pool, holder, &[&first_done]).await;
        overlapped.set(!first_done.get());
        let result = second.await;
        second_done.set(true);
        result
    };
    let release = async {
        settled(pool, holder, &[&first_done]).await;
        settled(pool, holder, &[&first_done, &second_done]).await;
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

/// Returns once every request not yet `done` waits for a lock that `holder` has, or for a request
/// that does. Any other wait passes by itself and says nothing about that lock: a commit with a
/// notification waits a moment for such commits in every database of the server.
async fn settled(pool: &PgPool, holder: i32, done: &[&Cell<bool>]) {
    let seen = async {
        while sqlx::query_scalar::<_, i64>(
            "WITH RECURSIVE behind (pid) AS ( \
               SELECT $1 UNION \
               SELECT a.pid FROM behind b JOIN pg_stat_activity a ON b.pid = ANY (pg_blocking_pids(a.pid)) \
                WHERE a.datname = current_database() AND a.wait_event_type = 'Lock') \
             SELECT count(*) - 1 FROM behind",
        )
        .bind(holder)
        .fetch_one(pool)
        .await
        .unwrap()
            < i64::try_from(done.iter().filter(|done| !done.get()).count()).unwrap()
        {}
    };
    tokio::time::timeout(Duration::from_secs(30), seen)
        .await
        .expect("each request finishes or waits for the held lock");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `second` has a connection wait for its other one, long enough for the helper to look.
    #[sqlx::test(migrations = false)]
    async fn a_wait_for_another_lock_does_not_let_go_of_the_held_one(pool: PgPool) {
        let lock = |key: i64| sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(key);
        let mut held = pool.begin().await.unwrap();
        lock(1).execute(held.as_mut()).await.unwrap();
        let second = async {
            let mut own = pool.begin().await.unwrap();
            lock(2).execute(own.as_mut()).await.unwrap();
            let waits = lock(2).execute(&pool);
            let ends = async {
                let slept = sqlx::query("SELECT pg_sleep(0.2)").execute(own.as_mut());
                slept.await.unwrap();
                own.commit().await.unwrap();
            };
            tokio::join!(waits, ends).0.unwrap();
        };
        let first = lock(1).execute(&pool);
        let beside = overlap(&pool, held, first, second).await;
        beside.first.unwrap();
        assert!(beside.overlapped && beside.meanwhile);
    }
}
