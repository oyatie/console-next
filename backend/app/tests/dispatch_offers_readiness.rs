// SPDX-License-Identifier: LicenseRef-Proprietary
//! The modules read offers dispatch offers only while the tenant's work-orders
//! module serves them: a ready entry never opens a 403 module_disabled.
#![cfg(feature = "workorder-dispatch")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "support/http.rs"]
mod http;
use ::http::StatusCode;
use sqlx::PgPool;

async fn offered(ctx: &http::Ctx) -> (bool, StatusCode) {
    let (status, modules) = ctx.call("GET", "/api/v1/onboarding/modules", None).await;
    assert_eq!(status, StatusCode::OK, "{modules}");
    let ready = modules
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["key"] == "dispatch_offers");
    let (route, body) = ctx.call("GET", "/api/v1/me/dispatch-offers", None).await;
    if route == StatusCode::FORBIDDEN {
        assert_eq!(body["error"]["code"], "module_disabled", "{body}");
    }
    (ready.unwrap()["ready"] == true, route)
}

async fn ready_only_while_the_tenant_serves_work_orders(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, user, &["SUPER_ADMIN"], None).await;
    assert_eq!(offered(&ctx).await, (false, StatusCode::FORBIDDEN));
    for (enabled, change_ref, expected) in [
        (true, "test-enrollment", (true, StatusCode::OK)),
        (false, "test-withdrawal", (false, StatusCode::FORBIDDEN)),
    ] {
        sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'work_orders',$2,$3)")
            .bind(org).bind(enabled).bind(change_ref).execute(&pool).await.unwrap();
        assert_eq!(offered(&ctx).await, expected, "{change_ref}");
    }
}

// Two names on purpose: the database runner runs a test under the default
// features the release image ships only when the `full` build lacks it.
#[cfg(feature = "full")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn dispatch_offers_are_ready_only_while_the_tenant_serves_work_orders(pool: PgPool) {
    ready_only_while_the_tenant_serves_work_orders(pool).await;
}

#[cfg(not(feature = "full"))]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_shipped_build_offers_dispatch_offers_only_while_the_tenant_serves_work_orders(
    pool: PgPool,
) {
    ready_only_while_the_tenant_serves_work_orders(pool).await;
}
