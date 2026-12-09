// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Integration coverage for approval route convergence: step-up enforcement,
//! bulk refusal of step-up documents, disbursement-scheduled visibility,
//! append-only multi-round step history, and widened step-order ceilings.
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::OrgId;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

async fn seed_payroll_run(
    pool: &PgPool,
    org: Uuid,
    submitter: Uuid,
    status: &str,
    label: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs \
         (org_id, kind, attribution_month, pay_date, period_start, period_end, \
          variable_period_start, variable_period_end, source_label, status, \
          submitted_by, submitted_at) \
         VALUES ($1, 'REGULAR', DATE '2026-12-01', DATE '2026-12-25', \
                 DATE '2026-12-01', DATE '2026-12-31', DATE '2026-11-16', DATE '2026-12-15', \
                 $2, $3, $4, now() - interval '1 minute') \
         RETURNING id",
    )
    .bind(org)
    .bind(label)
    .bind(status)
    .bind(submitter)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn decide_body(doc: &Value, decision: &str) -> Value {
    json!({
        "decision": decision,
        "seen_fingerprint": doc["fingerprint"],
        "opinion": "",
    })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn payroll_inbox_enforces_step_up_blocks_bulk_and_shows_disbursement_scheduled(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    let org_id = OrgId::from_uuid(org);
    pay_view::grant_manage(&pool, org_id, maker, None).await;
    pay_view::grant_manage(&pool, org_id, checker, None).await;

    let run_id = seed_payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Dec Payroll").await;
    let scheduled_id = seed_payroll_run(
        &pool,
        org,
        *maker.as_uuid(),
        "DISBURSEMENT_SCHEDULED",
        "Nov Scheduled Payroll",
    )
    .await;
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps \
         (org_id, run_id, round, step_order, step_kind, role_key, decision, decided_by, decided_at) \
         VALUES ($1, $2, 1, 1, 'APPROVE', 'executive', 'APPROVED', $3, now())",
    )
    .bind(org)
    .bind(scheduled_id)
    .bind(checker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let ctx = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;
    let uri = format!("/api/v1/approvals/payroll_run:{run_id}");
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["step_up_required"], json!(true));
    assert_eq!(doc["my_actions"]["kind"], "approve");
    assert_eq!(doc["my_actions"]["step_up_required"], json!(true));

    // Stale fingerprint fails with 409 before 428 step-up prompt.
    let (stale_status, stale_body) = ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(json!({
                "decision": "APPROVE",
                "seen_fingerprint": "stale-fp",
                "opinion": ""
            })),
        )
        .await;
    assert_eq!(stale_status, StatusCode::CONFLICT, "{stale_body}");
    assert_eq!(stale_body["error"]["code"], "approval_document_changed");

    // Unauthorized caller fails with 404 before 428 step-up prompt.
    let outsider = http::add_user(&pool, org, &["MEMBER"]).await;
    let outsider_ctx = fixtures::ctx(&pool, org, outsider, &["MEMBER"], None).await;
    let (hidden_status, _) = outsider_ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(decide_body(&doc, "APPROVE")),
        )
        .await;
    assert_eq!(hidden_status, StatusCode::NOT_FOUND);

    // Authorized approver without step_up receives 428 passkey_step_up_required.
    let (step_up_status, step_up_body) = ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(decide_body(&doc, "APPROVE")),
        )
        .await;
    assert_eq!(
        step_up_status,
        StatusCode::PRECONDITION_REQUIRED,
        "{step_up_body}"
    );
    assert_eq!(step_up_body["error"]["code"], "passkey_step_up_required");

    // Bulk approve refuses payroll runs with step_up_required.
    let (bulk_status, bulk_body) = ctx
        .call(
            "POST",
            "/api/v1/approvals/bulk-decision",
            Some(json!({
                "items": [{
                    "id": format!("payroll_run:{run_id}"),
                    "revision": doc["revision"],
                    "decision": "APPROVE"
                }]
            })),
        )
        .await;
    assert_eq!(bulk_status, StatusCode::OK, "{bulk_body}");
    assert_eq!(bulk_body["results"][0]["status"], "REFUSED");
    assert_eq!(bulk_body["results"][0]["error_code"], "step_up_required");

    // DISBURSEMENT_SCHEDULED run appears in completed box mapped to APPROVED.
    let (list_status, completed) = ctx
        .call(
            "GET",
            "/api/v1/approvals?box=completed&source=payroll",
            None,
        )
        .await;
    assert_eq!(list_status, StatusCode::OK, "{completed}");
    let items = completed["items"].as_array().unwrap();
    let found = items
        .iter()
        .find(|item| item["id"] == format!("payroll_run:{scheduled_id}"))
        .expect("disbursement-scheduled run must appear in completed box");
    assert_eq!(found["status"]["key"], "APPROVED");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn org_change_step_up_setting_gates_approve_with_428_while_reject_still_works(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    sqlx::query(
        "INSERT INTO tenant_setting_overrides \
         (org_id, key, value, effective_from, set_by, direction, onboarding_exempt) \
         VALUES ($1, 'approval.step_up.org_structure', 'true'::jsonb, now() - interval '1 minute', $2, 'STRICTER', true)",
    )
    .bind(org)
    .bind(maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    let id = fixtures::document(&pool, org, maker, "OC-STEPUP-0001").await;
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
    let id = fixtures::document(&pool, org, maker, "OC-ROUND-0001").await;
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
