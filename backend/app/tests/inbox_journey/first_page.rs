// SPDX-License-Identifier: LicenseRef-Proprietary
//! The 2,000-person first page under one forced plan mode.

use super::*;

/// Twenty first-page reads with every pooled connection under `mode`, held to the 300 ms p95.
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
    for _ in 0..20 {
        let started = Instant::now();
        let ((status, page), observed) = probe
            .measure(ctx.call("GET", &format!("{INBOX}?limit=50&filter=turn"), None))
            .await;
        peak = peak.max(observed);
        elapsed.push(started.elapsed());
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["items"].as_array().unwrap().len(), 50);
        assert_eq!(
            page["items"][0]["id"],
            format!("hr_exit:{exit}"),
            "D-day must rank on page 1 beyond 2,000 undated items"
        );
        assert_eq!(page["items"][0]["days_remaining"], 0);
    }
    elapsed.sort();
    let p95 = elapsed[18];
    eprintln!(
        "inbox: 2,000 product-created people, {mode}, 20 reads, p95={p95:?}, peak pooled leases={peak}, configured source cap={}, acquisitions={}",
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
