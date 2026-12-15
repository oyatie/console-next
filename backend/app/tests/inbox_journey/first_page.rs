// SPDX-License-Identifier: LicenseRef-Proprietary
//! The 2,000-person first page under one forced plan mode.

use super::*;

/// Reads before the timed ones: each pooled connection plans its statements on first use.
const WARM_UP: usize = 5;
/// Timed reads. A p95 of twenty was the 19th read, so two scheduler or IO stalls on a shared
/// runner decided it; of a hundred it is the 95th, and five stalls leave it on the page's cost.
const READS: usize = 100;

/// A hundred timed first-page reads with every pooled connection under `mode`, held to the
/// 300 ms p95.
pub(super) async fn within_budget(
    ctx: &http::Ctx,
    probe: &inbox_pool::Probe,
    exit: Uuid,
    mode: &str,
) {
    for mut lease in every_connection(probe).await {
        sqlx::query("SELECT set_config('plan_cache_mode', $1, false)")
            .bind(mode)
            .execute(lease.as_mut())
            .await
            .unwrap();
    }
    let mut elapsed = Vec::new();
    let mut peak = 0;
    probe.reset();
    for read in 0..WARM_UP + READS {
        let started = Instant::now();
        let ((status, page), observed) = probe
            .measure(ctx.call("GET", &format!("{INBOX}?limit=50&filter=turn"), None))
            .await;
        peak = peak.max(observed);
        let took = started.elapsed();
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["items"].as_array().unwrap().len(), 50);
        assert_eq!(
            page["items"][0]["id"],
            format!("hr_exit:{exit}"),
            "D-day must rank on page 1 beyond 2,000 undated items"
        );
        assert_eq!(page["items"][0]["days_remaining"], 0);
        if read >= WARM_UP {
            elapsed.push(took);
        }
    }
    elapsed.sort();
    // Nearest rank: the 95th of a hundred.
    let p95 = elapsed[(READS * 95).div_ceil(100) - 1];
    eprintln!(
        "inbox: 2,000 product-created people, {mode}, {READS} reads after {WARM_UP} untimed, p95={p95:?}, peak pooled leases={peak}, configured source cap={}, acquisitions={}",
        probe.cap(),
        probe.acquisitions()
    );
    // A replaced or reset connection would have read under the default mode instead.
    for mut lease in every_connection(probe).await {
        let held: String = sqlx::query_scalar("SELECT current_setting('plan_cache_mode')")
            .fetch_one(lease.as_mut())
            .await
            .unwrap();
        assert_eq!(
            held, mode,
            "a pooled connection left {mode} during the reads"
        );
    }
    assert!(
        peak < probe.pool.options().get_max_connections() as usize,
        "inbox exhausted its shared runtime pool: peak {peak}, source cap {}",
        probe.cap()
    );
    assert!(
        p95 <= StdDuration::from_millis(300),
        "{mode}: first-page p95 {p95:?} exceeds 300 ms"
    );
}

/// Every pooled connection, all leased at once so each is a distinct session.
async fn every_connection(
    probe: &inbox_pool::Probe,
) -> Vec<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    futures::future::join_all(
        (0..probe.pool.options().get_max_connections()).map(|_| probe.pool.acquire()),
    )
    .await
    .into_iter()
    .map(Result::unwrap)
    .collect()
}
