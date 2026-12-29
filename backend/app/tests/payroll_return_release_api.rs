// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A payroll return is offered and taken only while returns are released, and
//! only through the approvals inbox: there a released return stores the step
//! RETURNED and the run REJECTED, and the inbox reads it as returned. The
//! native decision route takes APPROVE or REJECT, as its contract says. The run
//! goes by its pay group and month, and says who sent it back and why.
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

/// Runs made in the application carry their own id as `source_label`: nobody is shown that.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_goes_by_its_group_and_month_and_says_who_sent_it_back_and_why(pool: PgPool) {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    for user in [maker, checker] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "x").await;
    fixtures::payroll_step(&pool, org, run, None).await;
    sqlx::query("UPDATE payroll_draft_runs SET source_label = id::text WHERE id = $1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    let named = async |name: &str| {
        sqlx::query("UPDATE pay_groups SET name = $2 FROM payroll_draft_runs r WHERE pay_groups.id = r.pay_group_id AND r.id = $1")
            .bind(run)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
    };
    named("Monthly staff").await;
    let officer = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let approver = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;

    let pay_run = json!({ "pay_group": "Monthly staff", "month": "2026-12", "kind": "REGULAR" });
    let (status, list) = approver
        .call("GET", "/api/v1/approvals?box=pending&q=monthly", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["items"][0]["pay_run"], pay_run, "{list}");
    // A run beside the regular one of the month goes by its pay date too.
    for (kind, name) in [
        ("OFF_CYCLE", "Monthly staff · 2026-12 · 2026-12-25"),
        ("REGULAR", "Monthly staff · 2026-12"),
    ] {
        sqlx::query("UPDATE payroll_draft_runs SET kind = $2 WHERE id = $1")
            .bind(run)
            .bind(kind)
            .execute(&pool)
            .await
            .unwrap();
        let (status, inbox) = approver
            .call("GET", "/api/v1/me/action-inbox?filter=turn", None)
            .await;
        assert_eq!(status, StatusCode::OK, "{inbox}");
        let task = inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["kind"] == "payroll")
            .unwrap();
        assert_eq!((&task["title"], &task["ref"]), (&json!(name), &json!(name)));
    }

    let uri = format!("/api/v1/approvals/payroll_run:{run}");
    let (status, doc) = approver.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["pay_run"], pay_run, "{doc}");
    let page = format!("/api/v1/payroll/runs/{run}");
    let (status, before) = officer.call("GET", &page, None).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert!(before["rejection"].is_null(), "{before}");

    // The name is not what is decided: a group renamed meanwhile refuses nobody.
    named("Office staff").await;
    let (status, body) = approver
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(json!({
                "decision": "REJECT", "seen_fingerprint": doc["fingerprint"],
                "opinion": "Settle the overtime first", "reason_code": "INSUFFICIENT_BASIS",
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let by: String =
        sqlx::query_scalar("SELECT display_name FROM person_accounts_current WHERE id = $1")
            .bind(checker.as_uuid())
            .fetch_one(&pool)
            .await
            .unwrap();
    let told = |detail: &Value| {
        let rejection = &detail["rejection"];
        assert_eq!(rejection["decision"], "REJECTED", "{detail}");
        assert_eq!(rejection["decided_by_name"], json!(by), "{detail}");
        assert!(rejection["decided_at"].is_string(), "{detail}");
        assert_eq!(rejection["reason_code"], "INSUFFICIENT_BASIS", "{detail}");
        assert_eq!(
            rejection["comment"], "Settle the overtime first",
            "{detail}"
        );
    };
    let (_, rejected) = officer.call("GET", &page, None).await;
    told(&rejected);

    // Taken back to work on, the run still says why; submitted again, it no longer does.
    let (status, body) = officer
        .call("POST", &format!("{page}/withdraw"), Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, reopened) = officer.call("GET", &page, None).await;
    assert_eq!(reopened["run"]["status"], "CALCULATED", "{reopened}");
    told(&reopened);
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps (org_id, run_id, round, step_order, step_kind, role_key) \
         VALUES ($1, $2, 2, 1, 'APPROVE', 'payroll_run_manage')",
    )
    .bind(org)
    .bind(run)
    .execute(&pool)
    .await
    .unwrap();
    let (_, again) = officer.call("GET", &page, None).await;
    assert!(again["rejection"].is_null(), "{again}");
}
