// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! The old POST had no body. Only an empty request can use that path.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::{Extension, Router};
use console_hr_adapter_postgres::HrService;
use console_hr_rest::corrections::{SETUP_START_OVER_PATH, setup_router};
use console_kernel_core::{BranchScope, OrgId};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

async fn post(app: &Router, body: &'static str, typed: bool) -> (StatusCode, Value) {
    let mut req = Request::post(SETUP_START_OVER_PATH);
    if typed {
        req = req.header("content-type", "application/json");
    }
    let response = app
        .clone()
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn legacy_empty_posts_reach_the_same_lock_and_invalid_counts_never_queue(pool: PgPool) {
    let org = OrgId::new();
    let user = seed_org_and_super_admin(&pool, *org.as_uuid(), "setup-http").await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(user.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let principal = Principal::new(user, org, [Role::SuperAdmin].into(), BranchScope::All);
    let app = setup_router(HrService::new(runtime_role_pool(&pool).await))
        .layer(Extension(principal.clone()));
    let stale = r#"{"runs":0,"people":19,"legal_entities":0,"workplaces":0,"departments":0}"#;
    let (status, error) = post(&app, stale, true).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "setup_start_over_counts_changed");
    for (body, typed) in [("{}", true), ("null", true), ("{", true), (stale, false)] {
        let (status, _) = post(&app, body, typed).await;
        assert!(matches!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY | StatusCode::BAD_REQUEST
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM setup_resets WHERE org_id = $1")
        .bind(org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);

    // Queue a competing reset. Both empty requests and matching counts must reach
    // the transaction guard without starting a second job.
    sqlx::query(
        "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal)
                 VALUES ($1, 'queued', '{}', $2, $3)",
    )
    .bind(org.as_uuid())
    .bind(user.as_uuid())
    .bind(serde_json::json!(principal))
    .execute(&pool)
    .await
    .unwrap();
    let current = r#"{"runs":0,"people":0,"legal_entities":0,"workplaces":0,"departments":0}"#;
    for (body, typed) in [("", false), ("", true), (current, true)] {
        let (status, error) = post(&app, body, typed).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(error["error"]["code"], "setup_resetting");
    }
}
