// SPDX-License-Identifier: LicenseRef-Proprietary
//! Exercise the same issued-document route and recipient binding as the ESS inbox.
use super::*;
use std::time::{Duration as Elapsed, Instant};
use tokio::task::JoinSet;

pub(super) fn payslip_to(recipient: UserId) -> EmitInboxDocCommand {
    EmitInboxDocCommand {
        actor: None,
        recipient,
        doc: NewInboxDoc::new(
            InboxDocKind::Payslip,
            "6월 급여명세",
            None,
            None,
            Some("payroll_run"),
            Some("PR-2026-06"),
            json!({ "net": 3_120_000, "base": 2_800_000 }),
        )
        .unwrap(),
        dedup_key: None,
        trace: TraceContext::generate(),
        occurred_at: OffsetDateTime::now_utc(),
    }
}

/// Timings start after issuing the documents and credentials. The runtime
/// pool, authentication, RLS and JSON projection are all inside the measurement.
async fn open_issued_payslips(pool: PgPool, recipients: usize, per_user: usize, connections: u32) {
    let key = SigningKey::generate();
    let private = key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public = key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let verifier = JwtVerifier::from_es256_public_pem(
        JwtSettings {
            issuer: TEST_ISSUER.into(),
            audience: TEST_AUDIENCE.into(),
            access_token_ttl: Duration::minutes(15),
        },
        public.as_bytes(),
    )
    .unwrap();
    let runtime = runtime_role_pool(&pool).await;
    // Keep the test harness's SET ROLE hook for every connection, including
    // the comparison at the serving process's share of a 60-connection box.
    let runtime = if connections == runtime.options().get_max_connections() {
        runtime
    } else {
        let options = runtime.options().clone().max_connections(connections);
        let settings = runtime.connect_options().as_ref().clone();
        runtime.close().await;
        options.connect_with(settings).await.unwrap()
    };
    let role: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&runtime)
        .await
        .unwrap();
    assert_eq!(role, "console_rt");
    let store = PgInboxStore::new(runtime.clone());
    let service = router(
        InboxRestState::new(store, Some(verifier)).with_passkey_step_up(Some(passkey_service())),
    );

    let mut writers = JoinSet::new();
    let setup = Instant::now();
    let mut people = Vec::with_capacity(recipients);
    for i in 0..recipients {
        let pool = pool.clone();
        writers.spawn(async move {
            let user = UserId::new();
            seed_user(&pool, user, &format!("Recipient {i}"), &["MEMBER"]).await;
            let store = PgInboxStore::new(pool);
            console_platform_request_context::scope_org(OrgId::one(), async {
                let mut ids = Vec::with_capacity(per_user);
                for _ in 0..per_user {
                    let doc = store.emit_inbox_doc(payslip_to(user)).await.unwrap();
                    ids.push(doc.id.to_string());
                }
                (user, ids)
            })
            .await
        });
        if writers.len() >= 4 {
            people.push(writers.join_next().await.unwrap().unwrap());
        }
    }
    while let Some(person) = writers.join_next().await {
        people.push(person.unwrap());
    }
    let expected = recipients * per_user;
    let unique: std::collections::HashSet<_> = people.iter().flat_map(|(_, ids)| ids).collect();
    assert_eq!(unique.len(), expected);
    let mut sessions = Vec::with_capacity(recipients);
    for (user, ids) in people {
        let token = issue_token(
            &pool,
            private.as_bytes(),
            public.as_bytes(),
            user,
            &["MEMBER"],
        )
        .await;
        sessions.push((token, ids));
    }
    // A foreign document must remain invisible even under a valid session.
    let foreign = format!("{ME_INBOX_DOCS_PATH}/{}", sessions[1].1[0]);
    let denied = get_json(service.clone(), &foreign, &sessions[0].0).await;
    assert_eq!(denied.status, StatusCode::NOT_FOUND);
    assert!(denied.json.get("payload").is_none());
    eprintln!(
        "{expected} issued documents, {recipients} sessions ready in {:?}",
        setup.elapsed()
    );

    let start = Instant::now();
    let mut clients = JoinSet::new();
    for (token, ids) in sessions {
        let service = service.clone();
        clients.spawn(async move {
            let mut results = Vec::with_capacity(ids.len());
            for id in ids {
                let uri = format!("{ME_INBOX_DOCS_PATH}/{id}");
                let since = Instant::now();
                let reply = get_json(service.clone(), &uri, &token).await;
                let elapsed = since.elapsed();
                if reply.status == StatusCode::OK {
                    assert_eq!(reply.json["id"], id);
                    assert_eq!(reply.json["kind"], "payslip");
                    assert_eq!(reply.json["locked"], false);
                    assert_eq!(reply.json["payload"]["net"], 3_120_000);
                } else {
                    assert!(reply.json.get("payload").is_none());
                }
                results.push((elapsed, reply.status));
            }
            results
        });
    }
    let mut latencies = Vec::with_capacity(expected);
    let mut statuses = std::collections::BTreeMap::new();
    let (mut saturated, mut samples) = (0, 0);
    let mut tick = tokio::time::interval(Elapsed::from_millis(20));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    while !clients.is_empty() {
        let client = tokio::select! {
            result = clients.join_next() => result.unwrap(),
            _ = tick.tick() => {
                samples += 1;
                if runtime.size() == connections && runtime.num_idle() == 0 {
                    saturated += 1;
                }
                continue;
            }
        };
        for (elapsed, status) in client.unwrap() {
            latencies.push(elapsed);
            *statuses.entry(status.as_u16()).or_insert(0usize) += 1;
        }
    }
    let elapsed = start.elapsed();
    assert_eq!(latencies.len(), expected);
    latencies.sort_unstable();
    let p99 = latencies[(expected * 99).div_ceil(100) - 1];
    eprintln!(
        "opens={expected} elapsed={elapsed:?} p50={:?} p99={p99:?} statuses={statuses:?} pool={connections} saturated={saturated}/{samples}",
        latencies[(expected - 1) / 2]
    );
    assert_eq!(statuses.get(&200), Some(&expected));
    if expected == 50_000 {
        assert!(
            elapsed <= Elapsed::from_secs(300),
            "five-minute budget exceeded"
        );
        assert!(
            p99 < Elapsed::from_millis(500),
            "p99 exceeds release budget"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn concurrent_self_service_opens_are_recipient_bound(pool: PgPool) {
    open_issued_payslips(pool, 4, 3, 4).await;
}

async fn enterprise_load(pool: PgPool, connections: u32) {
    // The SQLx harness normally runs all concurrent clients on a single executor.
    // Hold the HTTP executor constant when varying the database pool.
    tokio::task::spawn_blocking(move || {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap()
            .block_on(open_issued_payslips(pool, 1_000, 50, connections));
    })
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=inbox; reason=isolated 1000-session load test; expires=2027-01-22"]
async fn enterprise_issued_payslip_opens(pool: PgPool) {
    enterprise_load(pool, 4).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=inbox; reason=isolated API connection pool comparison; expires=2027-01-25"]
async fn enterprise_api_pool_payslip_opens(pool: PgPool) {
    // Matches registry_defaults_size_the_a1_box in app/src/config/db_pool.rs.
    enterprise_load(pool, 14).await;
}
