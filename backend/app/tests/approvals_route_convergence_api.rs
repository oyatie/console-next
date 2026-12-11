// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Integration coverage for org-change approval route convergence: step-up
//! enforcement, single-switch bulk approval, append-only multi-round step
//! history, and widened step-order ceilings.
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

/// Bulk decisions ship with the returns release.
const BULK: &str = "approvals,approvals-return-bulk-print";

fn decide_body(doc: &Value, decision: &str) -> Value {
    json!({
        "decision": decision,
        "seen_fingerprint": doc["fingerprint"],
        "opinion": "",
    })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn org_change_step_up_setting_gates_approve_with_428_while_reject_still_works(pool: PgPool) {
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

    let id = fixtures::document(&pool, org, maker, "OC-2026-0001").await;
    let ctx = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;
    let uri = format!("/api/v1/approvals/org_change:{id}");
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["step_up_required"], json!(true));
    assert_eq!(doc["my_actions"]["step_up_required"], json!(true));

    let (approve_status, approve_body) = ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(decide_body(&doc, "APPROVE")),
        )
        .await;
    assert_eq!(
        approve_status,
        StatusCode::PRECONDITION_REQUIRED,
        "{approve_body}"
    );
    assert_eq!(approve_body["error"]["code"], "passkey_step_up_required");

    // REJECT does not require step-up and succeeds cleanly.
    let (reject_status, reject_body) = ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(json!({
                "decision": "REJECT",
                "seen_fingerprint": doc["fingerprint"],
                "opinion": "needs revision",
                "reason_code": "INSUFFICIENT_BASIS"
            })),
        )
        .await;
    assert_eq!(reject_status, StatusCode::OK, "{reject_body}");
    assert_eq!(reject_body["decision"], "REJECTED");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn multi_round_steps_preserve_history_and_support_more_than_8_steps(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let id = fixtures::document(&pool, org, maker, "OC-2026-0002").await;
    // Mark round 1 step 1 as returned by checker, then append round 2 with 10 steps.
    sqlx::query(
        "UPDATE org_change_approval_steps \
         SET decision = 'RETURNED', decided_by = $2, decided_at = now() - interval '1 hour' \
         WHERE request_id = $1 AND round = 1 AND step_order = 1",
    )
    .bind(id)
    .bind(checker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    for step_order in 1..=10_i16 {
        sqlx::query(
            "INSERT INTO org_change_approval_steps \
             (org_id, request_id, round, step_order, role_key) \
             VALUES ($1, $2, 2, $3, 'org_unit_head')",
        )
        .bind(org)
        .bind(id)
        .bind(step_order)
        .execute(&pool)
        .await
        .unwrap();
    }

    let ctx = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;
    let (list_status, pending) = ctx.call("GET", "/api/v1/approvals?box=pending", None).await;
    assert_eq!(list_status, StatusCode::OK, "{pending}");
    assert_eq!(pending["counts"]["pending"], 1);
    assert_eq!(pending["items"][0]["route"].as_array().unwrap().len(), 10);
    assert_eq!(pending["items"][0]["route"][0]["role_key"], "org_unit_head");

    let round1_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM org_change_approval_steps WHERE request_id = $1 AND round = 1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(round1_rows, 2, "round 1 history must remain append-only");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn bulk_decision_honors_single_bulk_setting_switch(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let id = fixtures::document(&pool, org, maker, "OC-2026-0003").await;
    let ctx = fixtures::released(&pool, org, checker, &["EXECUTIVE"], None, BULK).await;
    let uri = format!("/api/v1/approvals/org_change:{id}");
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");

    // Default approval.bulk.org_structure is false -> refused per item.
    let (bulk_status, bulk_body) = ctx
        .call(
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(json!({
                "items": [{
                    "id": format!("org_change:{id}"),
                    "revision": doc["revision"],
                    "decision": "APPROVE"
                }]
            })),
        )
        .await;
    assert_eq!(bulk_status, StatusCode::OK, "{bulk_body}");
    assert_eq!(bulk_body["results"][0]["status"], "REFUSED");
    assert_eq!(
        bulk_body["results"][0]["error_code"],
        "bulk_decision_disabled"
    );

    // Enabling approval.bulk.org_structure unlocks bulk approval with no duplicate policy flag.
    // Seed an already-effective loosened policy override (bypassing the 24h loosening delay).
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO tenant_setting_overrides \
         (org_id, key, value, effective_from, set_by, reason_code, direction) \
         VALUES ($1, 'approval.bulk.org_structure', 'true'::jsonb, now() - interval '1 day', $2, 'policy_update', 'loosen')",
    )
    .bind(org)
    .bind(maker.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (ok_status, ok_body) = ctx
        .call(
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(json!({
                "items": [{
                    "id": format!("org_change:{id}"),
                    "revision": doc["revision"],
                    "decision": "APPROVE"
                }]
            })),
        )
        .await;
    assert_eq!(ok_status, StatusCode::OK, "{ok_body}");
    assert_eq!(ok_body["results"][0]["status"], "DECIDED");
    assert_eq!(ok_body["results"][0]["decision"], "APPROVED");
}
