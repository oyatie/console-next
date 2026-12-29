// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A screen's release toggle closes its new reads and writes on the server too:
//! refused while off, open once on, and an anonymous caller still meets
//! authentication.
//! The role-line domains the previous release cannot read follow their toggle.
#[path = "support/http.rs"]
mod http;

use ::http::{Request, StatusCode};
use axum::body::Body;
use console_app::{
    AppConfig, AppRole, AppState, DatabaseDependency, GATED_ROUTES, RELEASE_GATE_CODE, build_router,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const ROLES: &[&str] = &["SUPER_ADMIN"];
const WRITTEN: &[&str] = &[
    "audit_events",
    "action_inbox_comments",
    "roster_field_values",
    "roster_field_definitions",
    "tenant_setup_step_owners",
    "access_role_lines",
    "org_unit_head_appointments",
    "org_change_approval_steps",
];

/// A tenant's SUPER_ADMIN calling the real router released with `toggles`.
async fn signed_in(pool: &PgPool, toggles: &str) -> http::Ctx {
    let (org, user) = http::tenant(pool, ROLES).await;
    let mut ctx = http::ctx(pool, org, user, ROLES, None).await;
    let keys = http::keys();
    ctx.token = http::token(pool, &keys, org, user, ROLES).await;
    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        ("CONSOLE_JWT_ISSUER", "console-platform-auth".to_owned()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".to_owned()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", keys.1.clone()),
        ("CONSOLE_RELEASE_TOGGLES", toggles.to_owned()),
    ])
    .unwrap();
    let runtime = http::role_pool(pool, "console_rt", None).await;
    ctx.service =
        build_router(AppState::new(config, DatabaseDependency::Postgres(runtime)).unwrap());
    ctx
}

fn every_toggle() -> String {
    let mut toggles: Vec<&str> = GATED_ROUTES.iter().map(|(_, _, toggle)| *toggle).collect();
    toggles.push("leave-approval-grants");
    toggles.join(",")
}

/// A write sends an (empty) JSON body; a read sends none.
fn body(method: &str) -> Option<Value> {
    (method != "GET").then(|| json!({}))
}

fn uri(template: &str) -> String {
    template
        .split('/')
        .map(|part| {
            if part.starts_with('{') {
                "00000000-0000-4000-8000-000000000001"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

async fn written(pool: &PgPool, org: uuid::Uuid) -> Vec<i64> {
    let mut counts = Vec::new();
    for table in WRITTEN {
        counts.push(http::count(pool, table, org).await);
    }
    counts
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_gated_route_is_refused_while_its_toggle_is_off(pool: PgPool) {
    let ctx = signed_in(&pool, "approvals").await;
    let before = written(&pool, ctx.org).await;
    for (method, template, _) in GATED_ROUTES {
        let (status, body) = ctx.call(method, &uri(template), body(method)).await;
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some(RELEASE_GATE_CODE)),
            "{method} {template}: {body}"
        );
    }
    assert_eq!(
        written(&pool, ctx.org).await,
        before,
        "a refused write changes nothing"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_gated_route_is_reached_once_released(pool: PgPool) {
    let ctx = signed_in(&pool, &every_toggle()).await;
    for (method, template, _) in GATED_ROUTES {
        let (status, body) = ctx.call(method, &uri(template), body(method)).await;
        assert!(
            status != StatusCode::UNAUTHORIZED && body["error"]["code"] != RELEASE_GATE_CODE,
            "released {method} {template} must reach its route: {status} {body}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_anonymous_gated_route_still_meets_401(pool: PgPool) {
    let ctx = signed_in(&pool, "approvals").await;
    for (method, template, _) in GATED_ROUTES {
        let anonymous = Request::builder()
            .method(*method)
            .uri(uri(template))
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let status = ctx
            .service
            .clone()
            .oneshot(anonymous)
            .await
            .unwrap()
            .status();
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "anonymous {method} {template}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_held_domain_is_not_grantable_until_its_toggle_is_on(pool: PgPool) {
    let grantable = |catalog: &Value, domain: &str| {
        catalog["domains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["domain"] == domain)
            .unwrap()["grantable"]
            .clone()
    };
    let role = |domain: &str, level: &str| json!({ "name_ko": format!("{domain} role"), "lines": [{ "domain": domain, "levels": [level] }] });
    let held = signed_in(&pool, "approvals").await;
    let (_, catalog) = held.call("GET", "/api/v1/access/catalog", None).await;
    assert_eq!(
        (
            grantable(&catalog, "integrity"),
            grantable(&catalog, "leave")
        ),
        (json!(false), json!(false))
    );
    for (domain, level) in [("integrity", "view"), ("leave", "approve")] {
        let (status, body) = held
            .call("POST", "/api/v1/access/roles", Some(role(domain, level)))
            .await;
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Some("domain_not_grantable")
            ),
            "{domain}: {body}"
        );
    }

    let released = signed_in(&pool, &every_toggle()).await;
    let (_, catalog) = released.call("GET", "/api/v1/access/catalog", None).await;
    assert_eq!(
        (
            grantable(&catalog, "integrity"),
            grantable(&catalog, "leave")
        ),
        (json!(true), json!(true))
    );
    for (domain, level) in [("integrity", "view"), ("leave", "approve")] {
        let (status, body) = released
            .call("POST", "/api/v1/access/roles", Some(role(domain, level)))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{domain}: {body}");
    }
}
