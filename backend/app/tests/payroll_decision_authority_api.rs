// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Who may decide a payroll run, and what the audit keeps: a named approver
//! without payroll authority decides only on a delegator's, which is recorded;
//! the audit row says what was decided and for whom; a tenant that turned
//! return off cannot have a run returned through any path.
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_named_approver_without_pay_authority_decides_on_the_delegators_and_the_audit_says_so(
    pool: PgPool,
) {
    let (org, maker, manager) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), manager, None).await;
    let head = http::add_user(&pool, org, &["MEMBER"]).await;
    people::bind_user_to_distinct_person(&pool, head).await;
    fixtures::delegate(&pool, org, *manager.as_uuid(), *head.as_uuid()).await;
    let run =
        fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Head approves").await;
    // A legacy staging run: no pay group and none of the identity a pay group gives.
    sqlx::query(
        "UPDATE payroll_draft_runs SET pay_group_id = NULL, kind = NULL, attribution_month = NULL, \
         pay_date = NULL, variable_period_start = NULL, variable_period_end = NULL WHERE id = $1",
    )
    .bind(run)
    .execute(&pool)
    .await
    .unwrap();
    let step_id = fixtures::payroll_step(&pool, org, run, Some(*head.as_uuid())).await;

    let ctx = fixtures::ctx(&pool, org, head, &["MEMBER"], None).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, run).await;
    assert_eq!(status, StatusCode::OK, "{decided}");

    let (decided_by, delegate_for): (Uuid, Option<Uuid>) = sqlx::query_as(
        "SELECT decided_by, acted_as_delegate_for FROM payroll_run_approval_steps WHERE id = $1",
    )
    .bind(step_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(decided_by, *head.as_uuid());
    assert_eq!(
        delegate_for,
        Some(*manager.as_uuid()),
        "the authority used is the delegator's"
    );

    let snapshot: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'payroll_run.approval.decide'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(snapshot["decision"], "APPROVED");
    assert_eq!(snapshot["step_id"], step_id.to_string());
    assert_eq!(snapshot["run_status"], "APPROVED");
    assert_eq!(
        snapshot["acted_as_delegate_for"],
        manager.as_uuid().to_string()
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn return_is_refused_on_the_payroll_api_when_the_tenant_policy_turned_it_off(pool: PgPool) {
    let (org, maker, manager) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), manager, None).await;
    sqlx::query(
        "INSERT INTO approval_policies (org_id, doc_class, version, allow_return, created_by) \
         VALUES ($1, 'payroll_run', 1, false, $2)",
    )
    .bind(org)
    .bind(maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "No return").await;
    let step_id = fixtures::payroll_step(&pool, org, run, None).await;

    let ctx = fixtures::ctx(&pool, org, manager, &["EXECUTIVE"], None).await;
    let (status, body) = ctx
        .call(
            "POST",
            &format!("/api/v1/payroll/runs/{run}/decision"),
            Some(json!({ "decision": "RETURN", "reason": "Supporting documents incomplete" })),
        )
        .await;
    // The native route takes APPROVE or REJECT; a return goes through the approvals inbox.
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (decision, run_status): (String, String) = sqlx::query_as(
        "SELECT s.decision, r.status FROM payroll_run_approval_steps s \
         JOIN payroll_draft_runs r ON r.id = s.run_id WHERE s.id = $1",
    )
    .bind(step_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (decision.as_str(), run_status.as_str()),
        ("PENDING", "SUBMITTED")
    );

    let version = fixtures::run_version(&pool, org, run).await;
    let reject = json!({
        "decision": "REJECT", "reason": "Supporting documents incomplete", "expected_version": version,
    });
    let (status, body) = ctx
        .call(
            "POST",
            &format!("/api/v1/payroll/runs/{run}/decision"),
            Some(reject),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "rejecting stays open: {body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_named_approver_with_authority_over_the_runs_pay_group_decides_on_their_own(
    pool: PgPool,
) {
    let (org, maker, approver) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Scoped").await;
    let entity = fixtures::run_entity(&pool, run).await;
    // Authority over this run's pay group only, and a delegation from the
    // run's own submitter that separation of duties forbids using.
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), approver, Some(entity)).await;
    fixtures::delegate(&pool, org, *maker.as_uuid(), *approver.as_uuid()).await;
    let step_id = fixtures::payroll_step(&pool, org, run, Some(*approver.as_uuid())).await;

    let ctx = fixtures::ctx(&pool, org, approver, &["EXECUTIVE"], None).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, run).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    let delegate_for: Option<Uuid> = sqlx::query_scalar(
        "SELECT acted_as_delegate_for FROM payroll_run_approval_steps WHERE id = $1",
    )
    .bind(step_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(delegate_for, None, "own authority, not the submitter's");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_named_approver_scoped_to_another_entity_cannot_lean_on_the_submitters_delegation(
    pool: PgPool,
) {
    let (org, maker, approver) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Here").await;
    let other = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "There").await;
    let elsewhere = fixtures::run_entity(&pool, other).await;
    assert_ne!(elsewhere, fixtures::run_entity(&pool, run).await);
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), approver, Some(elsewhere)).await;
    fixtures::delegate(&pool, org, *maker.as_uuid(), *approver.as_uuid()).await;
    let step_id = fixtures::payroll_step(&pool, org, run, Some(*approver.as_uuid())).await;

    let ctx = fixtures::ctx(&pool, org, approver, &["EXECUTIVE"], None).await;
    let (status, refused) = fixtures::approve_in_inbox(&ctx, run).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(
        refused["error"]["code"],
        "approval_delegation_sod_violation"
    );
    let decision: String =
        sqlx::query_scalar("SELECT decision FROM payroll_run_approval_steps WHERE id = $1")
            .bind(step_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(decision, "PENDING");
}
