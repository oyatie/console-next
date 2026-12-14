// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Both org-change decision routes refuse what the tenant or the release does not
//! allow: an unreleased or disallowed return, a return without its reason, and an
//! approval without the passkey step-up the tenant requires. Refusals write nothing.
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const RETURNS: &str = "approvals,approvals-return-bulk-print";

async fn first_step(pool: &PgPool, id: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT id FROM org_change_approval_steps WHERE request_id = $1 AND step_order = 1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn state(pool: &PgPool, id: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_array((SELECT to_jsonb(r) FROM org_change_requests r WHERE r.id = $1), \
           (SELECT jsonb_agg(to_jsonb(s) ORDER BY s.round, s.step_order) FROM org_change_approval_steps s WHERE s.request_id = $1), \
           (SELECT count(*) FROM org_change_events e WHERE e.request_id = $1))",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn native(id: Uuid, step: Uuid) -> String {
    format!("/api/v1/org-changes/{id}/approval-steps/{step}/decision")
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_return_waits_for_its_release_on_both_routes(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let id = fixtures::document(&pool, org, maker, "OC-2026-0101").await;
    let step = first_step(&pool, id).await;
    let ctx = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;
    let before = state(&pool, id).await;

    let body = json!({ "decision": "RETURNED", "reason_code": "NEEDS_SUPPLEMENT" });
    let (status, refused) = ctx.call("POST", &native(id, step), Some(body)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "feature_not_released");

    let uri = format!("/api/v1/approvals/org_change:{id}");
    let (_, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(doc["my_actions"]["kind"], "approve");
    assert!(doc["my_actions"]["return"].is_null(), "{doc}");
    let body = json!({
        "decision": "RETURN", "seen_fingerprint": doc["fingerprint"], "opinion": "",
        "reason_code": "NEEDS_SUPPLEMENT",
    });
    let (status, refused) = ctx
        .call("POST", &format!("{uri}/decision"), Some(body))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"]["code"], "approval_return_not_allowed");
    assert_eq!(state(&pool, id).await, before);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_released_return_needs_the_policy_and_a_reason_on_the_org_change_route(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let id = fixtures::document(&pool, org, maker, "OC-2026-0102").await;
    let step = first_step(&pool, id).await;
    let ctx = fixtures::released(&pool, org, checker, &["EXECUTIVE"], None, RETURNS).await;
    let before = state(&pool, id).await;

    let (status, refused) = ctx
        .call(
            "POST",
            &native(id, step),
            Some(json!({ "decision": "RETURNED" })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"]["code"], "reason_code_required");
    assert_eq!(state(&pool, id).await, before);

    sqlx::query(
        "INSERT INTO approval_policies (org_id, doc_class, version, default_step_business_days, \
         allow_return, allow_delegation, active, created_by) \
         VALUES ($1, 'org_structure', 1, 2, false, true, true, $2)",
    )
    .bind(org)
    .bind(maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let body = json!({ "decision": "RETURNED", "reason_code": "NEEDS_SUPPLEMENT" });
    let (status, refused) = ctx
        .call("POST", &native(id, step), Some(body.clone()))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"]["code"], "approval_return_not_allowed");
    let (_, doc) = ctx
        .call("GET", &format!("/api/v1/approvals/org_change:{id}"), None)
        .await;
    assert!(doc["my_actions"]["return"].is_null(), "{doc}");
    assert_eq!(state(&pool, id).await, before);

    sqlx::query("UPDATE approval_policies SET allow_return = true WHERE org_id = $1")
        .bind(org)
        .execute(&pool)
        .await
        .unwrap();
    let (status, returned) = ctx.call("POST", &native(id, step), Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{returned}");
    assert_eq!(returned["status"], "RETURNED");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_org_change_route_refuses_an_approval_the_tenant_wants_stepped_up(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    sqlx::query(
        "INSERT INTO tenant_setting_overrides \
         (org_id, key, value, effective_from, set_by, reason_code, direction, onboarding_exempt) \
         VALUES ($1, 'approval.step_up.org_structure', 'true'::jsonb, now(), $2, 'policy_update', 'tighten', true)",
    )
    .bind(org)
    .bind(maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let id = fixtures::document(&pool, org, maker, "OC-2026-0103").await;
    let step = first_step(&pool, id).await;
    let ctx = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;
    let before = state(&pool, id).await;
    let (status, refused) = ctx
        .call(
            "POST",
            &native(id, step),
            Some(json!({ "decision": "APPROVED" })),
        )
        .await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED, "{refused}");
    assert_eq!(refused["error"]["code"], "passkey_step_up_required");
    assert_eq!(state(&pool, id).await, before);
}
