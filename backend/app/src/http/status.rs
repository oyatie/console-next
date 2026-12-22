//! Public synthetic evidence. No tenant reads, principal, writes or internal names.
//!
//! Cedar exemption: both routes are unauthenticated and tenant-free, so there is no principal or
//! tenant resource to decide on. They read one global aggregate (the dispatch worker's age) and
//! the listener's liveness; the tests below prove the bodies carry no tenant data.
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;
use axum::{Extension, Json};
use console_platform_request_context::TrustedClientIp;
use console_platform_request_context::rate_limit::{device_id, floor_to_window, ip_key};
use time::OffsetDateTime;

use crate::state::{AppState, DatabaseDependency};

pub(crate) const STATUS_ROUTE_PATHS: &[&str] =
    &["/api/v1/status/evidence", "/api/v1/status/events"];

/// Per-process, in-memory fixed-window caps for `GET /api/v1/status/evidence`.
///
/// The 5-second `EvidenceCache` bounds database reads to at most once per 5 s regardless of
/// total request volume, so there is intentionally no global denial bucket. Only abusive single
/// IPs or devices are throttled (well above observed synthetic probe and status-page load).
/// `MAX_TRACKED_KEYS` bounds memory only: past it an unseen key is admitted uncounted, as
/// `client_errors` does past its own bound. Refusing instead would shut out every new reader, the
/// probe included, for as long as a flood of fresh keys keeps the table full.
/// `TrustedClientIp` is derived by the trusted-proxy layer behind the tunnel; rollback is
/// reverting the `admit_evidence` guard in `evidence`.
pub(crate) const EVIDENCE_PER_IP_CAP: i64 = 120;
pub(crate) const EVIDENCE_PER_DEVICE_CAP: i64 = 120;
// A whole site allocation is one key, so rotating /64s cannot mint keys to fill the table.
const EVIDENCE_IPV6_PREFIX: u8 = 48;
pub(crate) const EVIDENCE_CACHE_TTL: Duration = Duration::from_secs(5);
const MAX_TRACKED_KEYS: usize = 10_000;

#[derive(Debug)]
struct EvidenceBuckets {
    window: OffsetDateTime,
    counts: HashMap<String, i64>,
}

impl EvidenceBuckets {
    fn new(now: OffsetDateTime) -> Self {
        Self {
            window: floor_to_window(now),
            counts: HashMap::new(),
        }
    }

    fn increment(&mut self, key: String, window: OffsetDateTime) -> i64 {
        if self.window != window {
            self.window = window;
            self.counts.clear();
        }
        if self.counts.len() >= MAX_TRACKED_KEYS && !self.counts.contains_key(&key) {
            return 1;
        }
        let count = self.counts.entry(key).or_insert(0);
        *count += 1;
        *count
    }
}

#[derive(Debug, Clone, Copy)]
struct CachedEvidence {
    worker_age_seconds: Option<i64>,
    cached_at: Instant,
}

#[derive(Debug, Default)]
struct EvidenceCache {
    entry: tokio::sync::Mutex<Option<CachedEvidence>>,
}

#[derive(Clone)]
struct EvidenceState {
    app: AppState,
    buckets: Arc<Mutex<EvidenceBuckets>>,
    cache: Arc<EvidenceCache>,
}

/// Rate-limited and short-TTL cached `GET /api/v1/status/evidence` handler.
pub(crate) fn evidence_get<S: Clone + Send + Sync + 'static>(app: &AppState) -> MethodRouter<S> {
    axum::routing::get(evidence).with_state(EvidenceState {
        app: app.clone(),
        buckets: Arc::new(Mutex::new(EvidenceBuckets::new(OffsetDateTime::now_utc()))),
        cache: Arc::new(EvidenceCache::default()),
    })
}

fn admit_evidence(
    buckets: &Mutex<EvidenceBuckets>,
    headers: &HeaderMap,
    client_ip: Option<TrustedClientIp>,
    now: OffsetDateTime,
) -> bool {
    let window = floor_to_window(now);
    let mut guard = buckets.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(ip) = client_ip
        && guard.increment(format!("ip:{}", ip_key(ip, EVIDENCE_IPV6_PREFIX)), window)
            > EVIDENCE_PER_IP_CAP
    {
        return false;
    }
    if let Some(device) = device_id(headers)
        && guard.increment(format!("dev:{device}"), window) > EVIDENCE_PER_DEVICE_CAP
    {
        return false;
    }
    true
}

async fn load_cached_evidence<E, F, Fut>(
    cache: &EvidenceCache,
    now: Instant,
    fetch: F,
) -> Result<Option<i64>, E>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Option<i64>, E>>,
{
    let mut guard = cache.entry.lock().await;
    if let Some(cached) = *guard
        && now.saturating_duration_since(cached.cached_at) < EVIDENCE_CACHE_TTL
    {
        return Ok(cached.worker_age_seconds);
    }
    match fetch().await {
        Ok(age) => {
            *guard = Some(CachedEvidence {
                worker_age_seconds: age,
                cached_at: now,
            });
            Ok(age)
        }
        Err(error) => {
            *guard = None;
            Err(error)
        }
    }
}

fn rate_limited() -> Response {
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(serde_json::json!({
            "error": {
                "code": "too_many_requests",
                "message": "too many requests",
            }
        })),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct EvidenceTime(OffsetDateTime);

async fn evidence(
    State(state): State<EvidenceState>,
    headers: HeaderMap,
    client_ip: Option<Extension<TrustedClientIp>>,
    #[cfg(test)] test_time: Option<Extension<EvidenceTime>>,
) -> Response {
    let ip = client_ip.map(|Extension(ip)| ip);
    let now = OffsetDateTime::now_utc();
    #[cfg(test)]
    let now = test_time.map_or(now, |Extension(EvidenceTime(at))| at);
    if !admit_evidence(&state.buckets, &headers, ip, now) {
        return rate_limited();
    }
    let DatabaseDependency::Postgres(pool) = &state.app.database else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match load_cached_evidence(&state.cache, Instant::now(), || {
        console_platform_jobs::status::worker_age_seconds(pool)
    })
    .await
    {
        Ok(age) => {
            Json(serde_json::json!({"schema": 1, "worker_age_seconds": age})).into_response()
        }
        Err(error) => {
            tracing::warn!(error = %error, "public worker evidence unavailable");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

pub(crate) async fn events(State(state): State<AppState>) -> Response {
    match state.realtime_hub {
        Some(hub) => console_platform_realtime::status::heartbeat(hub).await,
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::extract::ConnectInfo;
    use axum::http::Request;
    use console_platform_request_context::rate_limit::WINDOW;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tower::ServiceExt;

    #[tokio::test]
    async fn status_public_routes_refuse_missing_evidence_and_writes() {
        let config =
            crate::config::AppConfig::from_pairs([("CONSOLE_HTTP_ADDR", "127.0.0.1:0")]).unwrap();
        let app = crate::routes::build_router(
            AppState::new(config, DatabaseDependency::NotConfigured).unwrap(),
        );
        for path in STATUS_ROUTE_PATHS {
            let response = app
                .clone()
                .oneshot(Request::get(*path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(response.headers()["cache-control"], "no-store");
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            let text = String::from_utf8(body.to_vec()).unwrap();
            assert!(!text.contains("apalis") && !text.contains("worker_type"));
            let response = app
                .clone()
                .oneshot(Request::post(*path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        }
    }

    #[tokio::test]
    async fn status_evidence_enforces_per_ip_rate_limit_with_retry_after() {
        let config =
            crate::config::AppConfig::from_pairs([("CONSOLE_HTTP_ADDR", "127.0.0.1:0")]).unwrap();
        let app = crate::routes::build_router(
            AppState::new(config, DatabaseDependency::NotConfigured).unwrap(),
        );
        // The request loop can straddle a real UTC minute boundary on a busy runner.
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let req = |last: u8, at: OffsetDateTime| {
            let ip = [198, 51, 100, last];
            let mut r = Request::get(STATUS_ROUTE_PATHS[0])
                .body(Body::empty())
                .unwrap();
            r.extensions_mut().insert(EvidenceTime(at));
            r.extensions_mut()
                .insert(ConnectInfo(SocketAddr::from((ip, 40_000))));
            r
        };
        for _ in 0..EVIDENCE_PER_IP_CAP {
            let resp = app.clone().oneshot(req(10, now)).await.unwrap();
            assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        }
        let limited = app.clone().oneshot(req(10, now)).await.unwrap();
        assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(limited.headers()["retry-after"], "60");
        assert_eq!(limited.headers()["cache-control"], "no-store");

        let other = app.clone().oneshot(req(11, now)).await.unwrap();
        assert_eq!(other.status(), StatusCode::SERVICE_UNAVAILABLE);
        let reset = app.oneshot(req(10, now + WINDOW)).await.unwrap();
        assert_eq!(reset.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn status_evidence_never_drops_steady_probes_or_distinct_clients_without_global_bucket() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let buckets = Mutex::new(EvidenceBuckets::new(now));
        let headers = HeaderMap::new();
        // Steady synthetic probes (e.g., 1/sec from one probe IP) never drop under the 120/min cap.
        let probe_ip = Some(TrustedClientIp::new(IpAddr::V4(Ipv4Addr::new(
            198, 51, 100, 1,
        ))));
        for _ in 0..60 {
            assert!(admit_evidence(&buckets, &headers, probe_ip, now));
        }
        // High aggregate volume across distinct IPs never triggers a global refusal.
        for n in 0..800 {
            let octet_c = u8::try_from((n / 200) + 1).unwrap();
            let octet_d = u8::try_from((n % 200) + 1).unwrap();
            let ip = Some(TrustedClientIp::new(IpAddr::V4(Ipv4Addr::new(
                198, 51, octet_c, octet_d,
            ))));
            assert!(admit_evidence(&buckets, &headers, ip, now));
        }
        // Once an abusive IP hits its cap, the next window admits it again.
        let noisy_ip = Some(TrustedClientIp::new(IpAddr::V4(Ipv4Addr::new(
            198, 51, 109, 9,
        ))));
        for _ in 0..EVIDENCE_PER_IP_CAP {
            assert!(admit_evidence(&buckets, &headers, noisy_ip, now));
        }
        assert!(!admit_evidence(&buckets, &headers, noisy_ip, now));
        assert!(admit_evidence(&buckets, &headers, noisy_ip, now + WINDOW));
    }

    #[test]
    fn status_evidence_admits_unseen_clients_once_the_window_table_is_full() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let buckets = Mutex::new(EvidenceBuckets::new(now));
        let headers = HeaderMap::new();
        let prefix = |n: u16| {
            Some(TrustedClientIp::new(IpAddr::V6(Ipv6Addr::new(
                0x2001, 0xdb8, n, 0, 0, 0, 0, 1,
            ))))
        };
        let full = u16::try_from(MAX_TRACKED_KEYS).unwrap();
        for n in 0..full {
            assert!(admit_evidence(&buckets, &headers, prefix(n), now));
        }
        // A fresh /48 still gets in: a full table never shuts out a new reader.
        assert!(admit_evidence(&buckets, &headers, prefix(full), now));
        assert_eq!(
            buckets.lock().unwrap().counts.len(),
            MAX_TRACKED_KEYS,
            "the table stays at its bound"
        );
        // A client already counted keeps its own cap.
        for _ in 1..EVIDENCE_PER_IP_CAP {
            assert!(admit_evidence(&buckets, &headers, prefix(0), now));
        }
        assert!(!admit_evidence(&buckets, &headers, prefix(0), now));
    }

    fn v6(site: u16, subnet: u16) -> Option<TrustedClientIp> {
        Some(TrustedClientIp::new(IpAddr::V6(Ipv6Addr::new(
            0x2001, 0xdb8, site, subnet, 0, 0, 0, 1,
        ))))
    }

    #[test]
    fn status_evidence_counts_ipv6_by_its_48_and_ipv4_by_its_address() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let buckets = Mutex::new(EvidenceBuckets::new(now));
        let headers = HeaderMap::new();
        // Every /64 of one /48 spends the same counter.
        for subnet in 0..u16::try_from(EVIDENCE_PER_IP_CAP).unwrap() {
            assert!(admit_evidence(&buckets, &headers, v6(1, subnet), now));
        }
        assert!(!admit_evidence(&buckets, &headers, v6(1, 0xffff), now));
        assert_eq!(buckets.lock().unwrap().counts.len(), 1);
        assert!(admit_evidence(&buckets, &headers, v6(2, 0), now));
        let v4 = |d: u8| {
            Some(TrustedClientIp::new(IpAddr::V4(Ipv4Addr::new(
                198, 51, 100, d,
            ))))
        };
        for _ in 0..EVIDENCE_PER_IP_CAP {
            assert!(admit_evidence(&buckets, &headers, v4(1), now));
        }
        assert!(!admit_evidence(&buckets, &headers, v4(1), now));
        assert!(admit_evidence(&buckets, &headers, v4(2), now));
    }

    #[test]
    fn status_evidence_caps_a_counted_48_rotating_its_64s_past_the_table_bound() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let buckets = Mutex::new(EvidenceBuckets::new(now));
        let headers = HeaderMap::new();
        for site in 0..u16::try_from(MAX_TRACKED_KEYS).unwrap() {
            assert!(admit_evidence(&buckets, &headers, v6(site, 0), now));
        }
        // Past the bound a fresh /64 is no new key, so it cannot escape its /48's cap.
        for subnet in 1..u16::try_from(EVIDENCE_PER_IP_CAP).unwrap() {
            assert!(admit_evidence(&buckets, &headers, v6(0, subnet), now));
        }
        assert!(!admit_evidence(&buckets, &headers, v6(0, 0xffff), now));
    }

    #[tokio::test]
    async fn status_evidence_cache_hits_expires_and_never_caches_failures() {
        let cache = EvidenceCache::default();
        let reads = AtomicUsize::new(0);
        let t0 = Instant::now();

        let first = load_cached_evidence(&cache, t0, || {
            reads.fetch_add(1, Ordering::SeqCst);
            async { Ok::<_, &str>(Some(2)) }
        })
        .await;
        assert_eq!(first, Ok(Some(2)));
        assert_eq!(reads.load(Ordering::SeqCst), 1);

        // Within the 5s TTL window, probes share the cached value with no DB read.
        let hit = load_cached_evidence(&cache, t0 + Duration::from_secs(4), || {
            reads.fetch_add(1, Ordering::SeqCst);
            async { Ok::<_, &str>(Some(99)) }
        })
        .await;
        assert_eq!(hit, Ok(Some(2)));
        assert_eq!(reads.load(Ordering::SeqCst), 1);

        // At TTL expiry, the next probe refreshes from the database.
        let refreshed = load_cached_evidence(&cache, t0 + EVIDENCE_CACHE_TTL, || {
            reads.fetch_add(1, Ordering::SeqCst);
            async { Ok::<_, &str>(Some(7)) }
        })
        .await;
        assert_eq!(refreshed, Ok(Some(7)));
        assert_eq!(reads.load(Ordering::SeqCst), 2);

        // Failures are fail-closed and never cached.
        let failed = load_cached_evidence(&cache, t0 + EVIDENCE_CACHE_TTL * 2, || {
            reads.fetch_add(1, Ordering::SeqCst);
            async { Err::<Option<i64>, _>("db unavailable") }
        })
        .await;
        assert_eq!(failed, Err("db unavailable"));
        assert_eq!(reads.load(Ordering::SeqCst), 3);

        let recovered = load_cached_evidence(
            &cache,
            t0 + EVIDENCE_CACHE_TTL * 2 + Duration::from_secs(1),
            || {
                reads.fetch_add(1, Ordering::SeqCst);
                async { Ok::<_, &str>(Some(1)) }
            },
        )
        .await;
        assert_eq!(recovered, Ok(Some(1)));
        assert_eq!(reads.load(Ordering::SeqCst), 4);
    }

    #[cfg(feature = "test-postgres")]
    #[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
    async fn status_public_stream_reaches_listener_through_the_product_router(pool: sqlx::PgPool) {
        let config =
            crate::config::AppConfig::from_pairs([("CONSOLE_HTTP_ADDR", "127.0.0.1:0")]).unwrap();
        let state = AppState::new(config, DatabaseDependency::Postgres(pool)).unwrap();
        let hub = state.realtime_hub.clone().unwrap();
        let bridge = hub.start_postgres_listener().await.unwrap();
        let app = crate::routes::build_router(state);
        let response = app
            .clone()
            .oneshot(
                Request::get(STATUS_ROUTE_PATHS[1])
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(
            &to_bytes(response.into_body(), 1024).await.unwrap()[..],
            b": heartbeat\n\n"
        );
        let response = app
            .oneshot(
                Request::get(STATUS_ROUTE_PATHS[0])
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "absent worker registry cannot be green"
        );
        bridge.shutdown();
    }

    #[cfg(feature = "test-postgres")]
    #[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
    async fn status_public_evidence_answers_aggregate_age_only_beside_tenant_data(
        pool: sqlx::PgPool,
    ) {
        let org = uuid::Uuid::new_v4();
        console_platform_test_support::seed_org_and_super_admin(&pool, org, "status-tenant").await;
        // The worker registry is the apalis schema, which only its owner role migrates.
        let statement: String = sqlx::query_scalar(
            "SELECT format('ALTER DATABASE %I OWNER TO console_app', current_database())",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
            .execute(&pool)
            .await
            .unwrap();
        let mut owner = pool.acquire().await.unwrap().detach();
        sqlx::query("SET SESSION AUTHORIZATION console_app")
            .execute(&mut owner)
            .await
            .unwrap();
        console_platform_jobs::migrate_and_reconcile_apalis_postgres(&mut owner)
            .await
            .unwrap();
        drop(owner);
        let worker = format!("worker-{org}");
        sqlx::query(
            "INSERT INTO apalis.workers (id, worker_type, storage_name, last_seen) \
             VALUES ($1, $2, 'status-storage', NOW())",
        )
        .bind(&worker)
        .bind(console_platform_jobs::status::DISPATCH_QUEUE)
        .execute(&pool)
        .await
        .unwrap();
        let config =
            crate::config::AppConfig::from_pairs([("CONSOLE_HTTP_ADDR", "127.0.0.1:0")]).unwrap();
        let app = crate::routes::build_router(
            AppState::new(config, DatabaseDependency::Postgres(pool)).unwrap(),
        );
        let response = app
            .oneshot(
                Request::get(STATUS_ROUTE_PATHS[0])
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let text = String::from_utf8(to_bytes(response.into_body(), 4096).await.unwrap().to_vec())
            .unwrap();
        let body: serde_json::Value = serde_json::from_str(&text).unwrap();
        let age = body["worker_age_seconds"].as_i64().unwrap();
        assert!((0..=5).contains(&age), "{age}");
        assert_eq!(
            body,
            serde_json::json!({"schema": 1, "worker_age_seconds": age})
        );
        let slug = format!("org-{}", &org.simple().to_string()[..12]);
        for private in [
            org.to_string().as_str(),
            slug.as_str(),
            "status-tenant",
            worker.as_str(),
            "status-storage",
            console_platform_jobs::status::DISPATCH_QUEUE,
        ] {
            assert!(!text.contains(private), "{private} leaked: {text}");
        }
    }
}
