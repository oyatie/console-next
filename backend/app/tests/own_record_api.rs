// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A sole operator on no roster creates their own person record and links their account to
//! it in one command, through the full router as `console_rt`: a cancelled passkey writes
//! nothing, the passkey binds the name, anyone but the sole operator is refused with no record
//! written, and a replay returns the same receipt.

#[path = "support/self_service_harness.rs"]
mod support;

use console_app::{AppConfig, AppRole, AppState, DatabaseDependency, build_router};
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings, PasskeyService};
use console_platform_test_support::seed_org_and_super_admin;
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{call_json, gen_keys, role_pool, token_for};
use uuid::Uuid;

const OFFER: &str = "/api/v1/users/me/own-record";
const PREPARE: &str = "/api/v1/users/me/own-record/prepare";
const NAME: &str = "Avery Synthetic";

struct World {
    pool: PgPool,
    app: axum::Router,
    org: OrgId,
    actor: UserId,
    token: String,
    key: SoftKey,
    pems: (String, String),
}

fn app_router(pool: PgPool, priv_pem: String, pub_pem: String) -> axum::Router {
    let cfg = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".into()),
        ("CONSOLE_JWT_ISSUER", "console-platform-auth".into()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".into()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", pub_pem),
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", priv_pem),
        ("CONSOLE_WEBAUTHN_RP_ID", "example.com".into()),
        (
            "CONSOLE_WEBAUTHN_RP_ORIGIN",
            "https://auth.example.com".into(),
        ),
    ])
    .unwrap();
    build_router(AppState::new(cfg, DatabaseDependency::Postgres(pool)).unwrap())
}

/// The tenant's only operator, on no roster.
async fn world(pool: &PgPool) -> World {
    let org = OrgId::new();
    let actor = seed_org_and_super_admin(pool, *org.as_uuid(), "own-record").await;
    sqlx::query("UPDATE users SET is_tenant_ops=true, display_name=$2 WHERE id=$1")
        .bind(actor.as_uuid())
        .bind(NAME)
        .execute(pool)
        .await
        .unwrap();
    let (priv_pem, pub_pem) = gen_keys();
    let token = token_for(
        pool,
        &priv_pem,
        &pub_pem,
        org,
        actor,
        vec!["SUPER_ADMIN".into()],
        vec![],
    )
    .await;
    let key = SoftKey::enroll(pool, org, actor).await;
    let app = app_router(
        role_pool(pool, "console_rt").await,
        priv_pem.clone(),
        pub_pem.clone(),
    );
    World {
        pool: pool.clone(),
        app,
        org,
        actor,
        token,
        key,
        pems: (priv_pem, pub_pem),
    }
}

/// A token for the account's current authorization version: linking bumps it, so the session
/// a binding was made in must sign in again.
async fn reissued(w: &World) -> String {
    let (version, generation): (i64, i64) = sqlx::query_as(
        "SELECT version, session_generation FROM subject_authz_versions WHERE org_id=$1 AND user_id=$2",
    )
    .bind(w.org.as_uuid())
    .bind(w.actor.as_uuid())
    .fetch_one(&w.pool)
    .await
    .unwrap();
    let issuer = JwtIssuer::from_es256_pem(
        JwtSettings {
            issuer: "console-platform-auth".into(),
            audience: "console-api".into(),
            access_token_ttl: time::Duration::minutes(15),
        },
        w.pems.0.as_bytes(),
        w.pems.1.as_bytes(),
    )
    .unwrap();
    let input = AccessTokenInput {
        subject: w.actor,
        org_id: w.org,
        roles: vec!["SUPER_ADMIN".into()],
        branches: vec![],
        platform: false,
        support: None,
        read_only: false,
        display_name: None,
        feature_grants: vec![],
        authz_subject_version: version.try_into().unwrap(),
        authz_policy_version: 0,
        session_generation: generation.try_into().unwrap(),
        issued_at: time::OffsetDateTime::now_utc(),
    };
    console_platform_test_support::issue_session_token(&w.pool, &issuer, input, None, vec![]).await
}

async fn call(
    w: &World,
    method: &str,
    path: &str,
    body: Option<Value>,
    idem: &str,
) -> (StatusCode, Value) {
    let (status, _, body) = call_json(
        w.app.clone(),
        method,
        path,
        Some(&w.token),
        body,
        &[("Idempotency-Key", idem)],
    )
    .await;
    (status, body)
}

/// A passkey assertion over the binding prepared for `name`, as the browser makes one.
async fn proof(w: &mut World, name: &str) -> Value {
    let (status, prepared) = call(
        w,
        "POST",
        PREPARE,
        Some(json!({"name": name})),
        &Uuid::new_v4().to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prepared}");
    let binding = serde_json::from_value(prepared.clone()).unwrap();
    let mut ceremony = passkey_service()
        .start_mobile_step_up(&w.pool, *w.actor.as_uuid(), binding)
        .await
        .unwrap();
    PasskeyService::name_own_credentials(&w.pool, w.org, *w.actor.as_uuid(), &mut ceremony)
        .await
        .unwrap();
    let assertion = w
        .key
        .assert(&serde_json::to_value(ceremony.challenge).unwrap())
        .unwrap();
    json!({"binding": prepared, "assertion": {"ceremony_id": ceremony.ceremony_id, "credential": assertion}})
}

/// Employees of the tenant, the account's link, and the audit rows of the command.
async fn written(w: &World) -> (i64, Option<Uuid>, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM employees WHERE org_id=$1), \
                (SELECT employee_id FROM users WHERE id=$2), \
                (SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='employee.create'), \
                (SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='account_link.self_attested')",
    )
    .bind(w.org.as_uuid())
    .bind(w.actor.as_uuid())
    .fetch_one(&w.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_cancelled_passkeys_then_one_success_make_one_linked_record(pool: PgPool) {
    let mut w = world(&pool).await;
    let (status, offer) = call(&w, "GET", OFFER, None, &Uuid::new_v4().to_string()).await;
    assert_eq!((status, offer), (StatusCode::OK, json!({"offered": true})));
    // Twice the person prepares and dismisses the passkey prompt: nothing is sent after it.
    for _ in 0..2 {
        let (status, _) = call(
            &w,
            "POST",
            PREPARE,
            Some(json!({"name": NAME})),
            &Uuid::new_v4().to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(written(&w).await, (0, None, 0, 0));
    let step_up = proof(&mut w, NAME).await;
    let command = json!({"name": NAME, "step_up": step_up});
    let idem = Uuid::new_v4().to_string();
    let (status, receipt) = call(&w, "POST", OFFER, Some(command.clone()), &idem).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    let employee: Uuid = serde_json::from_value(receipt["employee_id"].clone()).unwrap();
    assert_eq!(written(&w).await, (1, Some(employee), 1, 1));
    let (name, placed): (String, bool) =
        sqlx::query_as("SELECT name, org_unit_id IS NOT NULL FROM employees WHERE id=$1")
            .bind(employee)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((name.as_str(), placed), (NAME, false));
    w.token = reissued(&w).await;
    // Nobody said when they were hired: the record asks, and no insurance filing is due from a made-up day.
    let (status, inbox) = call(
        &w,
        "GET",
        "/api/v1/me/action-inbox?limit=50",
        None,
        &Uuid::new_v4().to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{inbox}");
    let of_kind = |kind: &str| {
        let items = inbox["items"].as_array().unwrap().iter();
        items.filter(|i| i["kind"] == kind).collect::<Vec<_>>()
    };
    assert!(of_kind("insurance_filing").is_empty(), "{inbox}");
    let missing = &of_kind("register_review")[0]["context"]["register"]["missing_fields"];
    assert!(
        missing.as_array().unwrap().contains(&json!("hire")),
        "{inbox}"
    );
    // A lost response is asked again with the same key: the same receipt, nothing new.
    let (status, replayed) = call(&w, "POST", OFFER, Some(command), &idem).await;
    assert!(status.is_success(), "{status} {replayed}");
    assert_eq!(
        (&replayed["employee_id"], &replayed["attestation_id"]),
        (&receipt["employee_id"], &receipt["attestation_id"])
    );
    assert_eq!(written(&w).await, (1, Some(employee), 1, 1));
    // Linked now, the offer is over.
    let (status, refused) = call(&w, "GET", OFFER, None, &Uuid::new_v4().to_string()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_passkey_binds_the_name(pool: PgPool) {
    let mut w = world(&pool).await;
    let step_up = proof(&mut w, NAME).await;
    let (status, body) = call(
        &w,
        "POST",
        OFFER,
        Some(json!({"name": "Blake Synthetic", "step_up": step_up})),
        &Uuid::new_v4().to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "step_up_failed");
    let (status, body) = call(
        &w,
        "POST",
        OFFER,
        Some(json!({"name": NAME})),
        &Uuid::new_v4().to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{body}");
    assert_eq!(body["error"]["code"], "step_up_required");
    assert_eq!(written(&w).await, (0, None, 0, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_operator_who_is_not_the_only_one_is_refused_and_no_record_is_written(pool: PgPool) {
    let mut w = world(&pool).await;
    let step_up = proof(&mut w, NAME).await;
    // A second operator appears after the passkey was prepared.
    let other = UserId::new();
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id, is_tenant_ops) VALUES ($1, 'Second operator', ARRAY['SUPER_ADMIN'], $2, true)")
        .bind(other.as_uuid())
        .bind(w.org.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    for (method, path, body) in [
        ("GET", OFFER, None),
        ("POST", PREPARE, Some(json!({"name": NAME}))),
        (
            "POST",
            OFFER,
            Some(json!({"name": NAME, "step_up": step_up})),
        ),
    ] {
        let (status, refused) = call(&w, method, path, body, &Uuid::new_v4().to_string()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {refused}");
        assert_eq!(
            refused["error"]["code"], "account_link.refuse.solo_ineligible",
            "{path}"
        );
    }
    assert_eq!(written(&w).await, (0, None, 0, 0));
}
