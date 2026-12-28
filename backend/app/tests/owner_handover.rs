// SPDX-License-Identifier: LicenseRef-Proprietary
//! The last holder of the ops account leaves: a task from the day the exit is confirmed, and after the last day a login
//! that names the next holder and opens nothing else.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

#[path = "platform_second_operator_api/helpers.rs"]
mod enrolment;
#[path = "authz_middleware_invariant/openapi_ops.rs"]
mod openapi_ops;
#[path = "support/self_service_profile_seed.rs"]
mod seed;
#[path = "support/self_service_harness.rs"]
mod support;

use axum::Router;
use console_app::{AppConfig, AppRole, AppState, DatabaseDependency, build_router};
use console_hr_adapter_postgres::HrError;
use console_kernel_core::UserId;
use console_platform_authz::access::revoke_privileged_access;
use console_platform_db::with_audits;
use console_platform_provisioning::BootstrapCredentialStore;
use console_platform_request_context::OWNER_HANDOVER_ROUTES;
use console_platform_test_support::soft_passkey::SoftKey;
use http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{call_json, gen_keys, role_pool, token_for};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const OPS: &str = "/api/v1/access/ops";
const HOLDERS: &str = "/api/v1/access/ops/holders";
const INBOX: &str = "/api/v1/me/action-inbox";

struct World {
    app: Router,
    owner: PgPool,
    fx: seed::SeededProfileFixture,
    keys: (String, String),
}

/// The only holder of the ops account, a linked employee whose exit is confirmed for `last_day`.
async fn last_owner(owner: PgPool, last_day: &str) -> World {
    let keys = gen_keys();
    let fx = seed::seed_profile_fixture(&owner, &keys.0, &keys.1).await;
    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".into()),
        ("CONSOLE_JWT_ISSUER", "console-platform-auth".into()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".into()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", keys.1.clone()),
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", keys.0.clone()),
        ("CONSOLE_WEBAUTHN_RP_ID", "example.com".into()),
        (
            "CONSOLE_WEBAUTHN_RP_ORIGIN",
            "https://auth.example.com".into(),
        ),
    ])
    .unwrap();
    let runtime = role_pool(&owner, "console_rt").await;
    let app = build_router(AppState::new(config, DatabaseDependency::Postgres(runtime)).unwrap());
    let holder = fx.user_a.as_uuid();
    for (sql, value) in [
        (
            "UPDATE users SET is_tenant_ops = true, roles = ARRAY['SUPER_ADMIN'] WHERE id = $1 AND $2 <> ''",
            last_day,
        ),
        (
            "UPDATE users SET is_tenant_ops = false WHERE is_tenant_ops AND id <> $1 AND $2 <> '' \
              AND org_id = (SELECT org_id FROM users WHERE id = $1)",
            last_day,
        ),
        (
            "UPDATE employees SET employment_status = 'EXITED', exit_date = $2, exit_on = $2::date \
              WHERE id = (SELECT employee_id FROM users WHERE id = $1) AND $2::date <= now()::date",
            last_day,
        ),
        // An exit confirmed ahead waits for its day as an event.
        (
            "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, from_status, to_status, \
                 effective_date, comment, created_by, state) \
             SELECT org_id, employee_id, 'TERMINATE', 'ACTIVE', 'EXITED', $2, 'leaves', id, 'SCHEDULED' \
               FROM users WHERE id = $1 AND $2::date > now()::date",
            last_day,
        ),
    ] {
        sqlx::query(sql)
            .bind(holder)
            .bind(value)
            .execute(&owner)
            .await
            .unwrap();
    }
    World {
        app,
        owner,
        fx,
        keys,
    }
}

impl World {
    async fn token(&self, user: UserId, roles: &[&str]) -> String {
        let token = token_for(
            &self.owner,
            &self.keys.0,
            &self.keys.1,
            self.fx.org_a,
            user,
            roles.iter().map(|role| (*role).to_owned()).collect(),
            vec![],
        )
        .await;
        let path = "/api/v1/auth/privacy-consent/status";
        let (status, documents) = self.call("POST", path, &token, Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK, "{documents}");
        let body = json!({
            "privacy": documents["privacy"], "terms": documents["terms"],
            "privacy_collection": true, "terms_of_service": true,
        });
        let path = "/api/v1/auth/privacy-consent/accept";
        let (status, accepted) = self.call("POST", path, &token, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{accepted}");
        token
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let key = Uuid::new_v4().to_string();
        let (status, _, body) = call_json(
            self.app.clone(),
            method,
            uri,
            Some(token),
            body,
            &[("Idempotency-Key", &key)],
        )
        .await;
        (status, body)
    }

    async fn colleague(&self, name: &str) -> UserId {
        let user = UserId::new();
        sqlx::query(
            "INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, $2, '{}', $3)",
        )
        .bind(user.as_uuid())
        .bind(name)
        .bind(self.fx.org_a.as_uuid())
        .execute(&self.owner)
        .await
        .unwrap();
        user
    }

    /// A role over access, held in the whole company.
    async fn administers_access(&self, user: UserId) {
        let org = self.fx.org_a.as_uuid();
        let role: Uuid = sqlx::query_scalar(
            "WITH role AS (INSERT INTO access_roles (org_id, name_ko, status, version, created_by) \
                 VALUES ($1, 'Access', 'ACTIVE', 1, $2) RETURNING id), \
             version AS (INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by) \
                 SELECT $1, id, 1, 'Access', 'ACTIVE', 'SETUP', $2 FROM role) SELECT id FROM role",
        )
        .bind(org)
        .bind(self.fx.user_a.as_uuid())
        .fetch_one(&self.owner)
        .await
        .unwrap();
        sqlx::query("INSERT INTO access_role_lines (org_id, role_id, version, domain, levels) VALUES ($1, $2, 1, 'access', ARRAY['view', 'edit'])")
            .bind(org).bind(role).execute(&self.owner).await.unwrap();
        sqlx::query("INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, valid_from, change_mode, reason_code, granted_by) \
                     VALUES ($1, $2, $3, 'TENANT', now() - interval '1 day', 'SETUP', 'NEW_HIRE', $4)")
            .bind(org).bind(user.as_uuid()).bind(role).bind(self.fx.user_a.as_uuid())
            .execute(&self.owner).await.unwrap();
    }

    async fn tasks(&self, token: &str) -> Vec<Value> {
        let (status, page) = self.call("GET", INBOX, token, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["kind"] == "ops_handover")
            .cloned()
            .collect()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_the_last_day_the_last_owner_names_the_next_and_nothing_else(owner: PgPool) {
    let mut w = last_owner(owner, "2026-01-31").await;
    let token = w.token(w.fx.user_a, &["SUPER_ADMIN"]).await;
    let next = w.colleague("Next holder").await;
    SoftKey::enroll(&w.owner, w.fx.org_a, next).await;

    let mut open = Vec::new();
    for op in openapi_ops::openapi_operations() {
        let listed = OWNER_HANDOVER_ROUTES
            .iter()
            .any(|(method, path)| *method == op.method && *path == op.path);
        // Signing out would end this session.
        if listed || op.path.ends_with("/auth/logout") {
            continue;
        }
        let path = openapi_ops::materialize_path(&op.path);
        let body = (op.method != Method::GET).then(|| json!({}));
        let (status, answer) = w.call(op.method.as_str(), &path, &token, body).await;
        if status.is_success() && op.requires_bearer_auth {
            open.push(format!("{} {} {status}", op.method, op.path));
        }
        assert_ne!(
            status,
            StatusCode::INTERNAL_SERVER_ERROR,
            "{} {answer}",
            op.path
        );
    }
    assert_eq!(open, Vec::<String>::new(), "open to an owner who has left");
    let (status, refused) = w.call("GET", "/api/v1/users", &token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "owner_handover_only");

    let (status, read) = w.call("GET", OPS, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert!(
        read["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|one| one["account_id"] == json!(next))
    );
    let step_up = w.fx.key.step_up(&w.owner).await;
    let body = json!({ "account_id": next, "step_up": step_up });
    let (status, named) = w.call("POST", HOLDERS, &token, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{named}");
    assert_eq!(named["holders"].as_array().unwrap().len(), 2);
}

/// From the confirmation on: a task for the holder and for whoever administers access, never for anybody else.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_confirmed_exit_of_the_last_owner_is_a_task(owner: PgPool) {
    let w = last_owner(owner, "2099-12-31").await;
    let holder = w.token(w.fx.user_a, &["SUPER_ADMIN"]).await;
    let (admin, other) = (
        w.colleague("Access admin").await,
        w.colleague("Colleague").await,
    );
    w.administers_access(admin).await;
    let admin = w.token(admin, &[]).await;
    for token in [&holder, &admin] {
        let tasks = w.tasks(token).await;
        assert_eq!(tasks.len(), 1, "{tasks:?}");
        assert_eq!(tasks[0]["links"][0]["kind"], "ops_holders");
        assert_eq!(tasks[0]["links"][0]["id"], json!(w.fx.user_a));
        assert!(tasks[0]["due"].as_str().unwrap().starts_with("2099-12-31"));
    }
    let other = w.token(other, &[]).await;
    assert!(w.tasks(&other).await.is_empty());

    // Named: the task is done.
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE display_name = 'Colleague'")
        .execute(&w.owner)
        .await
        .unwrap();
    assert!(w.tasks(&holder).await.is_empty());
}

/// regression: our recovery could not reopen a company whose last owner has left, for the login recovered was refused the
/// registering of its passkey; and it could name nobody where everybody with a passkey has a role.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recovered_company_is_handed_to_somebody_with_roles(owner: PgPool) {
    let w = last_owner(owner, "2026-01-31").await;
    let lead = w.colleague("HR lead").await;
    SoftKey::enroll(&w.owner, w.fx.org_a, lead).await;
    w.administers_access(lead).await;

    let code = BootstrapCredentialStore::default()
        .reset_credentials_for_user(
            &w.owner,
            w.fx.user_a,
            *w.fx.user_a.as_uuid(),
            w.fx.org_a,
            OffsetDateTime::now_utc(),
            Duration::minutes(10),
        )
        .await
        .unwrap();
    let mut session = enrolment::complete_otp_passkey_enrolment(&w.app, code.token.as_str()).await;
    let token = session.access_token.clone();
    let (status, refused) = w.call("GET", "/api/v1/users", &token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "owner_handover_only");

    let (_, read) = w.call("GET", OPS, &token, None).await;
    let candidates = read["candidates"].as_array().expect("candidates");
    assert!(
        candidates
            .iter()
            .any(|one| one["account_id"] == json!(lead)),
        "{read}"
    );
    let start = Some(json!({ "identifier": session.sign_in_id }));
    let (_, start) = w
        .call("POST", "/api/v1/auth/passkey/login/start", &token, start)
        .await;
    let challenge = serde_json::from_value(start["challenge"].clone()).unwrap();
    let credential = session
        .authenticator
        .do_authentication(enrolment::ORIGIN.parse().unwrap(), challenge)
        .unwrap();
    let step_up = json!({ "ceremony_id": start["ceremony_id"], "credential": credential });
    let body = json!({ "account_id": lead, "step_up": step_up });
    let (status, named) = w.call("POST", HOLDERS, &token, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{named}");
    let roles: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM access_grants WHERE account_id = $1 AND status = 'ACTIVE'",
    )
    .bind(lead.as_uuid())
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(roles, 1, "the role stays beside it");
}

/// An only owner whose access ends at the confirmation has the handover left, whatever days are still ahead.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn access_that_ends_at_the_confirmation_leaves_the_handover(owner: PgPool) {
    let w = last_owner(owner, "2099-12-31").await;
    let token = w.token(w.fx.user_a, &["SUPER_ADMIN"]).await;
    let (status, users) = w.call("GET", "/api/v1/users", &token, None).await;
    assert_eq!(status, StatusCode::OK, "the last days are worked: {users}");

    let employee: Uuid = sqlx::query_scalar("SELECT employee_id FROM users WHERE id = $1")
        .bind(w.fx.user_a.as_uuid())
        .fetch_one(&w.owner)
        .await
        .unwrap();
    let (org, now) = (w.fx.org_a, OffsetDateTime::now_utc());
    with_audits::<_, _, HrError>(&w.owner, org, move |tx| {
        Box::pin(async move {
            Ok(revoke_privileged_access(tx, org, employee, now, None, None, now).await?)
        })
    })
    .await
    .unwrap();
    let token = w.token(w.fx.user_a, &["SUPER_ADMIN"]).await;
    let (status, refused) = w.call("GET", "/api/v1/users", &token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "owner_handover_only");
    let (status, read) = w.call("GET", OPS, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
}
