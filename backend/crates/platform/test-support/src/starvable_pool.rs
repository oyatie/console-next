// SPDX-License-Identifier: LicenseRef-Proprietary
//! Pools that tests starve on purpose to prove what a pool timeout does.

use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

/// Opens `options` as a pool a test can starve: its short acquire timeout bounds only a starved
/// acquire. Every connection opens in the background, outside that timeout, since a busy machine
/// can take longer to connect; the pool returns once they are idle, and an acquire then takes
/// one without a round trip.
pub async fn starvable_pool(options: PgPoolOptions, connect: PgConnectOptions) -> PgPool {
    let size = options.get_max_connections();
    let pool = options
        // Without an idle reaper the pool opens its minimum at once, outside the acquire timeout.
        .min_connections(size)
        .idle_timeout(None)
        .max_lifetime(None)
        .test_before_acquire(false)
        .connect_lazy_with(connect);
    until_idle(&pool, size as usize).await;
    pool
}

/// Waits until `count` of `pool`'s connections are idle. A connection a test just released pings
/// the server before it is idle again, and an acquire meanwhile waits on the acquire timeout.
pub async fn until_idle(pool: &PgPool, count: usize) {
    tokio::time::timeout(Duration::from_secs(60), async {
        while pool.num_idle() < count {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the pool's connections went idle");
}
