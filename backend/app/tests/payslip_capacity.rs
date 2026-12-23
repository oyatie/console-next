// SPDX-License-Identifier: LicenseRef-Proprietary
//! Run against an isolated SQLx database on a 60-connection test server. The
//! serving and command logins must be provisioned with independent credentials.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "support/apalis.rs"]
mod apalis;
#[path = "support/http.rs"]
mod fixture;

use axum::{
    Router,
    body::{Body, to_bytes},
};
use console_app::{AppRole, AppState, build_router};
use console_inbox_rest::ME_INBOX_DOCS_PATH;
use http::{Request, StatusCode, header};
use serde_json::Value;
use sqlx::PgPool;
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::Barrier, task::JoinSet};
use tower::ServiceExt;
use uuid::Uuid;

const READERS: usize = 1_000;
const EACH: usize = 50;
const OPENS: usize = READERS * EACH;

async fn service(pool: &PgPool, keys: &(String, String)) -> AppState {
    let max: String = sqlx::query_scalar("SHOW max_connections")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(max, "60", "run on the isolated 60-connection instance");
    // Reuse only the disposable database address. Never copy the migration
    // owner's password, startup options or role into a serving connection.
    let db = pool.connect_options();
    let mut url = url::Url::parse("postgresql://console_rt@localhost").unwrap();
    url.set_host(Some(db.get_host())).unwrap();
    url.set_port(Some(db.get_port())).unwrap();
    url.set_path(db.get_database().unwrap());
    if let Some(socket) = db.get_socket() {
        url.query_pairs_mut()
            .append_pair("host", socket.to_str().unwrap());
    }
    let connections = [
        (
            "DATABASE_URL",
            "console_rt",
            "CONSOLE_TEST_RUNTIME_PASSWORD",
        ),
        (
            "LEAVE_COMMAND_DATABASE_URL",
            "console_leave_cmd",
            "CONSOLE_TEST_LEAVE_PASSWORD",
        ),
        (
            "ONTOLOGY_COMMAND_DATABASE_URL",
            "console_ontology_cmd",
            "CONSOLE_TEST_ONTOLOGY_PASSWORD",
        ),
        (
            "PLATFORM_FORCE_COMMAND_DATABASE_URL",
            "console_platform_force_cmd",
            "CONSOLE_TEST_FORCE_PASSWORD",
        ),
    ]
    .map(|(setting, role, variable)| {
        let password = std::env::var(variable)
            .unwrap_or_else(|_| panic!("missing {variable} for the disposable instance"));
        let mut connection = url.clone();
        connection.set_username(role).unwrap();
        connection.set_password(Some(&password)).unwrap();
        (setting, connection.into())
    });
    let config = fixture::app_config(keys, connections);
    assert_eq!(
        config.db_pool.runtime_pool_size(AppRole::Api, 60).unwrap(),
        14
    );
    apalis::provision(pool).await;
    AppState::from_config(config)
        .await
        .expect("direct serving login and runtime checks")
}

struct Reader {
    token: String,
    ids: Vec<Uuid>,
    net: i64,
}

// Seed the read model outside the measurement. Alternate tenants so that a
// pooled connection will repeatedly serve unrelated principals and tenants.
async fn recipients(pool: &PgPool, keys: &(String, String)) -> Vec<Reader> {
    let (a, _) = fixture::tenant(pool, &["SUPER_ADMIN"]).await;
    let (b, _) = fixture::tenant(pool, &["SUPER_ADMIN"]).await;
    let mut readers = Vec::with_capacity(READERS);
    for i in 0..READERS {
        let org = if i % 2 == 0 { a } else { b };
        let user = fixture::add_user(pool, org, &["MEMBER"]).await;
        let net = 3_120_000 + i64::try_from(i).unwrap();
        // rls-arming: ok owner seeds distinct synthetic documents before the runtime-only reads
        let ids = sqlx::query_scalar(
            "INSERT INTO inbox_docs (org_id,recipient_user_id,kind,title,payload,source_kind,source_id)
             SELECT $1,$2,'payslip','Monthly pay',jsonb_build_object('net',$3::bigint),
                    'payroll_run','load-' || n FROM generate_series(1,$4) AS n RETURNING id"
        ).bind(org).bind(user.as_uuid()).bind(net).bind(i32::try_from(EACH).unwrap())
            .fetch_all(pool).await.unwrap();
        assert_eq!(ids.len(), EACH);
        let token = fixture::token(pool, keys, org, user, &["MEMBER"]).await;
        readers.push(Reader { token, ids, net });
    }
    readers
}

async fn open(app: &Router, token: &str, id: Uuid) -> (StatusCode, Value) {
    let request = Request::get(format!("{ME_INBOX_DOCS_PATH}/{id}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).expect("JSON response"),
    )
}

async fn isolation_check(app: &Router, readers: &[Reader]) {
    for other in [1, 2] {
        // another tenant, then another recipient in the same tenant
        let (status, body) = open(app, &readers[0].token, readers[other].ids[0]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "foreign recipient {other}");
        assert!(body.get("payload").is_none());
    }
}

fn percentile_99(samples: &mut [Duration]) -> Option<Duration> {
    samples.sort_unstable();
    let rank = (samples.len() * 99).div_ceil(100);
    rank.checked_sub(1).map(|i| samples[i])
}

async fn workload(pool: PgPool, spacing: Duration) {
    let keys = fixture::keys();
    let state = service(&pool, &keys).await;
    let app = build_router(state.clone());
    let readers = recipients(&pool, &keys).await;
    isolation_check(&app, &readers).await;
    let mut tasks = JoinSet::new();
    let barrier = Arc::new(Barrier::new(READERS + 1));
    let started = Instant::now();
    for (index, reader) in readers.into_iter().enumerate() {
        let app = app.clone();
        let ready = barrier.clone();
        tasks.spawn(async move {
            let mut times = Vec::with_capacity(EACH);
            ready.wait().await;
            for (round, id) in reader.ids.iter().enumerate() {
                // Use a fixed timeline across all readers. Charge timer slips
                // and prior slow responses to the scheduled request.
                let due = if spacing.is_zero() {
                    Instant::now()
                } else {
                    let slot = u32::try_from(round * READERS + index).unwrap();
                    let due = started + spacing * slot;
                    tokio::time::sleep_until(due.into()).await;
                    due
                };
                let sent = Instant::now();
                let (status, body) = open(&app, &reader.token, *id).await;
                let received = Instant::now();
                times.push((status, received - due, sent - due, received - sent));
                if status == StatusCode::OK {
                    assert_eq!(body["id"], id.to_string());
                    assert_eq!(body["kind"], "payslip");
                    assert_eq!(body["locked"], false);
                    assert_eq!(body["payload"]["net"], reader.net);
                } else {
                    assert!(body.get("payload").is_none());
                }
            }
            (reader, times)
        });
    }
    let mut statuses = BTreeMap::new();
    let mut times = Vec::with_capacity(OPENS);
    let mut successes = Vec::with_capacity(OPENS);
    let mut dispatch = Vec::with_capacity(OPENS);
    let mut responses = Vec::with_capacity(OPENS);
    let mut completed = Vec::with_capacity(READERS);
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut observations, mut at_limit, mut peak_active, mut lock_waits) = (0, 0, 0, 0);
    let (mut peak_login, mut peak_total) = (0, 0);
    barrier.wait().await;
    while !tasks.is_empty() {
        let (reader, samples) = tokio::select! {
            result = tasks.join_next() => result.unwrap().unwrap(),
            _ = tick.tick() => {
                // Separate owner connection, restricted to aggregate counters
                // for this test database. Do not read request text.
                let (limit, size, idle) = state.serving_pool_counts().expect("runtime pool");
                assert_eq!(limit, 14);
                assert!(size <= limit, "runtime connection budget exceeded");
                let (connected, all, active, waiting): (i64, i64, i64, i64) = sqlx::query_as(
                    "SELECT count(*) FILTER (WHERE usename = 'console_rt'), count(*),
                            count(*) FILTER (WHERE state = 'active'),
                            count(*) FILTER (WHERE wait_event_type = 'Lock')
                     FROM pg_stat_activity WHERE datname = current_database()
                     AND usename IN ('console_rt','console_leave_cmd','console_ontology_cmd','console_platform_force_cmd')"
                ).fetch_one(&pool).await.unwrap();
                peak_login = peak_login.max(connected);
                peak_total = peak_total.max(all);
                observations += 1;
                at_limit += usize::from(size == limit && idle == 0);
                peak_active = peak_active.max(active);
                lock_waits += usize::from(waiting > 0);
                continue;
            }
        };
        completed.push(reader);
        for (status, total, delay, response) in samples {
            *statuses.entry(status.as_u16()).or_insert(0_usize) += 1;
            times.push(total);
            dispatch.push(delay);
            if status == StatusCode::OK {
                successes.push(total);
                responses.push(response);
            }
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(times.len(), OPENS);
    let p99 = percentile_99(&mut times).unwrap();
    // Refusals can be faster than a successful open. Report the two
    // populations separately and keep scheduling delay in the release check.
    eprintln!(
        "p99: dispatch_all={:?} successful_from_schedule={:?} successful_from_send={:?}",
        percentile_99(&mut dispatch),
        percentile_99(&mut successes),
        percentile_99(&mut responses),
    );
    eprintln!(
        "full router: spacing={spacing:?} opens={OPENS} elapsed={elapsed:?} p50={:?} p99={p99:?} statuses={statuses:?}",
        times[(OPENS - 1) / 2]
    );
    eprintln!(
        "pool: 14 busy in {at_limit}/{observations} samples, peak login={peak_login}, peak total={peak_total}, peak active={peak_active}, samples with lock waits={lock_waits}"
    );
    assert!(
        peak_total <= 20,
        "application exceeded its API process share"
    );
    assert!(peak_active > 0, "no active serving connections observed");
    // A grant or recipient mismatch must also be refused after pool reuse.
    completed.sort_by_key(|reader| reader.net);
    isolation_check(&app, &completed).await;
    assert_eq!(
        statuses.get(&200),
        Some(&OPENS),
        "every issued document must open"
    );
    assert!(
        elapsed <= Duration::from_secs(300),
        "five-minute budget exceeded"
    );
    assert!(
        p99 < Duration::from_millis(500),
        "p99 exceeds release budget"
    );
}

async fn measure(pool: PgPool, spacing: Duration) {
    tokio::task::spawn_blocking(move || {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap()
            .block_on(workload(pool, spacing));
    })
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=inbox; reason=isolated serving login and 1000 concurrent sessions; expires=2027-01-26"]
async fn enterprise_payslip_serving_capacity(pool: PgPool) {
    // 250 opens a second. Every reader opens one document every four seconds.
    measure(pool, Duration::from_millis(4)).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=inbox; reason=isolated simultaneous request burst; expires=2027-01-27"]
async fn enterprise_payslip_serving_burst(pool: PgPool) {
    measure(pool, Duration::ZERO).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=inbox; reason=isolated five minute delivery window; expires=2027-02-01"]
async fn enterprise_payslip_five_minute_window(pool: PgPool) {
    // Spread 50,000 opens across 295 seconds. The remaining five seconds
    // allow the final readers to finish before the original 300 s deadline.
    measure(pool, Duration::from_micros(5_900)).await;
}
