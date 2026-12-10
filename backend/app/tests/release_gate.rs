// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A screen's release toggle closes its new writes on the server too: refused
//! while off, open once on, and an anonymous caller still meets authentication.
#[path = "support/http.rs"]
mod http;

use ::http::{Request, StatusCode};
use axum::body::Body;
use console_app::{
    AppConfig, AppRole, AppState, DatabaseDependency, GATED_WRITES, RELEASE_GATE_CODE, build_router,
};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

const ROLES: &[&str] = &["SUPER_ADMIN"];
const WRITTEN: &[&str] = &[
    "audit_events",
    "action_inbox_comments",
    "roster_field_values",
    "tenant_setup_step_owners",
];

fn router(runtime: PgPool, public_pem: &str, toggles: &str) -> axum::Router {
    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        ("CONSOLE_JWT_ISSUER", "console-platform-auth".to_owned()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".to_owned()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", public_pem.to_owned()),
        ("CONSOLE_RELEASE_TOGGLES", toggles.to_owned()),
    ])
    .unwrap();
    build_router(AppState::new(config, DatabaseDependency::Postgres(runtime)).unwrap())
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
async fn gated_writes_are_refused_until_released_and_anonymous_calls_still_meet_401(pool: PgPool) {
    let (org, user) = http::tenant(&pool, ROLES).await;
    let mut ctx = http::ctx(&pool, org, user, ROLES, None).await;
    let keys = http::keys();
    ctx.token = http::token(&pool, &keys, org, user, ROLES).await;
    let runtime = http::role_pool(&pool, "console_rt", None).await;
    let every: Vec<&str> = GATED_WRITES.iter().map(|(_, _, toggle)| *toggle).collect();

    ctx.service = router(runtime.clone(), &keys.1, "approvals");
    let before = written(&pool, org).await;
    for (method, template, _) in GATED_WRITES {
        let (status, body) = ctx.call(method, &uri(template), Some(json!({}))).await;
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some(RELEASE_GATE_CODE)),
            "{method} {template}: {body}"
        );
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
    assert_eq!(
        written(&pool, org).await,
        before,
        "a refused write changes nothing"
    );

    ctx.service = router(runtime, &keys.1, &every.join(","));
    for (method, template, _) in GATED_WRITES {
        let (status, body) = ctx.call(method, &uri(template), Some(json!({}))).await;
        assert!(
            status != StatusCode::UNAUTHORIZED && body["error"]["code"] != RELEASE_GATE_CODE,
            "released {method} {template} must reach its route: {status} {body}"
        );
    }
}
