// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Approval policies and delegations wait for their release, and only the delegator
//! hands over their own approval authority. Refusals write nothing.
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

const POLICIES: &str = "approvals,approval-policies-ui";
const POLICY: &str = "/api/v1/approval-policies/org_structure";
const DELEGATIONS: &str = "/api/v1/approval-delegations";

fn policy(role_key: &str) -> Value {
    json!({
        "due_mode": "BUSINESS_DAYS", "default_step_business_days": 2,
        "allow_return": true, "allow_delegation": true,
        "steps": [{
            "step_order": 1, "step_kind": "APPROVE", "resolver_kind": "GRANT_HOLDER",
            "role_key": role_key, "user_id": null, "business_days_override": null,
            "allow_acting_head": false, "co_head_rule": "ANY",
        }],
    })
}

fn delegation(delegator: Option<Uuid>, delegate: Uuid) -> Value {
    let from = time::OffsetDateTime::now_utc().date() + time::Duration::days(1);
    json!({
        "delegator_user_id": delegator, "delegate_user_id": delegate,
        "valid_from": from.to_string(), "valid_to": (from + time::Duration::days(5)).to_string(),
        "reason": "Annual leave",
    })
}

async fn rows(pool: &PgPool, org: Uuid) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM approval_policies WHERE org_id = $1), \
                (SELECT count(*) FROM approval_delegations WHERE org_id = $1)",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn policies_and_delegations_wait_for_their_release(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let ctx = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let (status, body) = ctx.call("PUT", POLICY, Some(policy("org::approve"))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "feature_not_released");
    let body = delegation(None, *checker.as_uuid());
    let (status, body) = ctx.call("POST", DELEGATIONS, Some(body)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "feature_not_released");
    assert_eq!(rows(&pool, org).await, (0, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settings_editor_neither_delegates_for_someone_nor_names_an_unknown_grant(pool: PgPool) {
    let (org, _, checker) = fixtures::setup(&pool).await;
    let editor = http::add_user(&pool, org, &["MEMBER"]).await;
    grants::grant_levels(&pool, editor, "settings", &["view", "edit"]).await;
    let ctx = fixtures::released(&pool, org, editor, &["MEMBER"], None, POLICIES).await;

    let on_behalf = delegation(Some(*checker.as_uuid()), *editor.as_uuid());
    let (status, body) = ctx.call("POST", DELEGATIONS, Some(on_behalf)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "approval_delegation_not_delegator");

    let (status, body) = ctx.call("PUT", POLICY, Some(policy("finance"))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "approval_policy_grant_unknown");
    assert_eq!(rows(&pool, org).await, (0, 0));

    let (status, body) = ctx.call("PUT", POLICY, Some(policy("pay::approve"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn without_settings_authority_no_policy_is_saved_and_no_one_elses_delegation_revoked(
    pool: PgPool,
) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let delegator = fixtures::released(&pool, org, checker, &["EXECUTIVE"], None, POLICIES).await;
    let own = delegation(None, *maker.as_uuid());
    let (status, created) = delegator.call("POST", DELEGATIONS, Some(own)).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");

    let member = http::add_user(&pool, org, &["MEMBER"]).await;
    let ctx = fixtures::released(&pool, org, member, &["MEMBER"], None, POLICIES).await;
    let (status, body) = ctx.call("PUT", POLICY, Some(policy("org::approve"))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let revoke = format!("{DELEGATIONS}/{}/revoke", created["id"].as_str().unwrap());
    let (status, body) = ctx.call("POST", &revoke, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let revoked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM approval_delegations WHERE org_id = $1 AND revoked_at IS NOT NULL",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((rows(&pool, org).await, revoked), ((0, 1), 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_policy_saved_from_a_stale_version_is_refused(pool: PgPool) {
    let (org, maker, _) = fixtures::setup(&pool).await;
    let ctx = fixtures::released(&pool, org, maker, &["SUPER_ADMIN"], None, POLICIES).await;
    let opened_at = |version: i64| {
        let mut body = policy("org::approve");
        body["expected_version"] = json!(version);
        body
    };
    let (status, body) = ctx.call("PUT", POLICY, Some(opened_at(0))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["version"], 1);
    // A second editor opened the policy before the first save.
    let (status, body) = ctx.call("PUT", POLICY, Some(opened_at(0))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "stale_revision");
    assert_eq!(rows(&pool, org).await, (1, 0));
    let (status, body) = ctx.call("PUT", POLICY, Some(opened_at(1))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // A client that names no version saves as before.
    let (status, body) = ctx.call("PUT", POLICY, Some(policy("org::approve"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["version"], 3);
}
