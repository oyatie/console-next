// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A payroll return is offered and taken only while returns are released, and
//! only through the approvals inbox: there a released return stores the step
//! RETURNED and the run REJECTED, and the inbox reads it as returned. The
//! native decision route takes APPROVE or REJECT, as its contract says.
#[path = "support/approvals.rs"]
mod fixtures;
#[allow(dead_code)]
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

async fn state(pool: &PgPool, step: Uuid) -> (String, String) {
    sqlx::query_as(
        "SELECT s.decision, r.status FROM payroll_run_approval_steps s \
         JOIN payroll_draft_runs r ON r.id = s.run_id WHERE s.id = $1",
    )
    .bind(step)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn returned(ctx: &http::Ctx, run: Uuid) -> (Value, StatusCode, Value) {
    let uri = format!("/api/v1/approvals/payroll_run:{run}");
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    let body = json!({
        "decision": "RETURN", "seen_fingerprint": doc["fingerprint"], "opinion": "",
        "reason_code": "NEEDS_SUPPLEMENT",
    });
    let (status, answer) = ctx
        .call("POST", &format!("{uri}/decision"), Some(body))
        .await;
    (doc, status, answer)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payroll_return_waits_for_its_release_and_goes_through_the_inbox(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), checker, None).await;
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Return").await;
    let step = fixtures::payroll_step(&pool, org, run, None).await;

    let unreleased = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;
    let (doc, status, body) = returned(&unreleased, run).await;
    assert!(
        doc["my_actions"]["return"].is_null(),
        "no return offered: {doc}"
    );
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "feature_not_released", "{body}");
    let native = format!("/api/v1/payroll/runs/{run}/decision");
    let (status, body) = unreleased
        .call(
            "POST",
            &native,
            Some(json!({ "decision": "RETURN", "reason": "Supporting documents incomplete" })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        state(&pool, step).await,
        ("PENDING".to_owned(), "SUBMITTED".to_owned())
    );

    let ctx = fixtures::released(
        &pool,
        org,
        checker,
        &["EXECUTIVE"],
        None,
        "approvals,approvals-return-bulk-print",
    )
    .await;
    let (doc, status, body) = returned(&ctx, run).await;
    assert!(!doc["my_actions"]["return"].is_null(), "{doc}");
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["status"], "RETURNED",
        "the inbox reads it as returned: {body}"
    );
    assert_eq!(
        state(&pool, step).await,
        ("RETURNED".to_owned(), "REJECTED".to_owned())
    );
}
