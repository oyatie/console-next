// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG18 integration tests for the rules every decision route shares: release gates
//! the previous release depends on, returns, step-up, and revising a returned request.
#[path = "step_authority/support.rs"]
mod support;

use console_orgchange_adapter_postgres::OrgChangeReleases;
use console_orgchange_domain::{OrgChangeStatus, StepDecisionCommand};
use console_platform_request_context::scope_org;
use serde_json::json;
use sqlx::PgPool;
use support::*;
use uuid::Uuid;

fn returning(reason_code: Option<&str>) -> StepDecisionCommand {
    StepDecisionCommand {
        returned: true,
        memo: Some("Needs the headcount".into()),
        reason_code: reason_code.map(str::to_owned),
        ..Default::default()
    }
}

/// The values the previous release's `from_db` parsers accept, copied from it.
const OLD_STATUSES: &[&str] = &[
    "DRAFT",
    "PRECHECKED",
    "IN_APPROVAL",
    "APPROVED",
    "APPLIED",
    "SETTLING",
    "ARCHIVED",
    "REJECTED",
    "CANCELLED",
];
const OLD_ROLE_KEYS: &[&str] = &["hr", "finance", "legal", "executive"];
const OLD_DECISIONS: &[&str] = &["PENDING", "APPROVED", "REJECTED"];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_previous_release_reads_every_row_written_before_the_releases(pool: PgPool) {
    let w = world(&pool, "unreleased", OrgChangeReleases::default()).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (second, _) = person(&w, "second", APPROVES).await;
    // A saved policy (as a release that allows saving one would leave it) is not followed.
    policy(&w, &[("NAMED_USER", None, Some(*approver.as_uuid()))]).await;
    let id = draft(&w, drafter, None).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let roles: Vec<&str> = submitted
        .approval_steps
        .iter()
        .map(|s| s.role_key.as_str())
        .collect();
    assert_eq!(roles, OLD_ROLE_KEYS);

    let step = submitted.approval_steps[0].id;
    let before = snapshot(&pool, id).await;
    let refused = scope_org(
        w.org,
        w.store
            .decide_step_command(approver, id, step, returning(Some("NEEDS_SUPPLEMENT"))),
    )
    .await;
    assert_eq!(code(refused), Some("feature_not_released"));
    assert_eq!(snapshot(&pool, id).await, before);
    scope_org(w.org, w.store.decide_step(approver, id, step, true, None))
        .await
        .unwrap();
    let next = submitted.approval_steps[1].id;
    scope_org(w.org, w.store.decide_step(second, id, next, false, None))
        .await
        .unwrap();

    // The previous release's reads, verbatim: its request list and detail parse each
    // value, and its decide counts PENDING steps across rounds.
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM org_change_requests WHERE org_id = $1")
            .bind(*w.org.as_uuid())
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(
        statuses.iter().all(|s| OLD_STATUSES.contains(&s.as_str())),
        "{statuses:?}"
    );
    // Its detail read, as its pod runs it: the runtime role with the tenant armed.
    let mut old_pod = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(old_pod.as_mut())
        .await
        .unwrap();
    let steps: Vec<(Uuid, i16, String, String)> = sqlx::query_as(
        "SELECT s.id, s.step_order, s.role_key, s.decision \
         FROM (SELECT s.id, s.step_order, s.role_key, s.decision, s.decided_by, \
         u.display_name AS decided_by_name, s.decided_at, s.memo \
         FROM org_change_approval_steps s LEFT JOIN person_accounts_current u ON u.id = s.decided_by \
         WHERE s.request_id = $1 ORDER BY s.step_order) s",
    )
    .bind(id)
    .fetch_all(old_pod.as_mut())
    .await
    .unwrap();
    assert_eq!(steps.len(), 4);
    for (_, _, role, decision) in &steps {
        assert!(OLD_ROLE_KEYS.contains(&role.as_str()), "{role}");
        assert!(OLD_DECISIONS.contains(&decision.as_str()), "{decision}");
    }
    let rounds: Vec<i16> = sqlx::query_scalar(
        "SELECT DISTINCT round FROM org_change_approval_steps WHERE org_id = $1",
    )
    .bind(*w.org.as_uuid())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rounds, [1]);
    let old_pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM org_change_approval_steps WHERE request_id = $1 AND decision = 'PENDING'",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(old_pending, 2);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_return_needs_the_policy_and_a_catalog_reason(pool: PgPool) {
    let w = world(&pool, "return-rules", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let id = draft(&w, drafter, None).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let step = submitted.approval_steps[0].id;
    let before = snapshot(&pool, id).await;
    for (reason, refusal) in [
        (None, "reason_code_required"),
        (Some("NOT_A_CODE"), "reason_code_invalid"),
    ] {
        let refused = scope_org(
            w.org,
            w.store
                .decide_step_command(approver, id, step, returning(reason)),
        )
        .await;
        assert_eq!(code(refused), Some(refusal));
        assert_eq!(snapshot(&pool, id).await, before);
    }

    sqlx::query(
        "INSERT INTO approval_policies (org_id, doc_class, version, default_step_business_days, \
         allow_return, allow_delegation, active, created_by) \
         VALUES ($1, 'org_structure', 1, 2, false, true, true, $2)",
    )
    .bind(*w.org.as_uuid())
    .bind(*w.admin.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let refused = scope_org(
        w.org,
        w.store
            .decide_step_command(approver, id, step, returning(Some("NEEDS_SUPPLEMENT"))),
    )
    .await;
    assert_eq!(code(refused), Some("approval_return_not_allowed"));
    assert_eq!(snapshot(&pool, id).await, before);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rejection_keeps_only_a_catalog_rejection_reason(pool: PgPool) {
    let w = world(&pool, "reject-reason", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let id = draft(&w, drafter, None).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let step = submitted.approval_steps[0].id;
    let rejecting = |reason: Option<&str>| StepDecisionCommand {
        memo: Some("Not this quarter".into()),
        reason_code: reason.map(str::to_owned),
        ..Default::default()
    };
    let before = snapshot(&pool, id).await;
    // A return's reason, a tenant code nobody defined and a malformed code are refused.
    for reason in ["NEEDS_SUPPLEMENT", "T_RETIRED", "NOT_A_CODE"] {
        let refused = scope_org(
            w.org,
            w.store
                .decide_step_command(approver, id, step, rejecting(Some(reason))),
        )
        .await;
        assert_eq!(code(refused), Some("reason_code_invalid"), "{reason}");
        assert_eq!(snapshot(&pool, id).await, before, "{reason}");
    }
    // The approvals console keeps the decider's opinion with the note in the memo.
    let mut long = rejecting(Some("WRONG_TARGET"));
    long.memo = Some("opinion ".repeat(175));
    let rejected = scope_org(w.org, w.store.decide_step_command(approver, id, step, long))
        .await
        .unwrap();
    assert_eq!(rejected.summary.status, OrgChangeStatus::Rejected);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_requiring_step_up_refuses_an_unverified_approval_on_every_route(pool: PgPool) {
    let w = world(&pool, "step-up", RELEASED).await;
    setting(
        &pool,
        w.org,
        w.admin,
        "approval.step_up.org_structure",
        json!(true),
    )
    .await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (second, _) = person(&w, "second", APPROVES).await;
    let id = draft(&w, drafter, None).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let step = submitted.approval_steps[0].id;
    let before = snapshot(&pool, id).await;
    let refused = scope_org(w.org, w.store.decide_step(approver, id, step, true, None)).await;
    assert_eq!(code(refused), Some("passkey_step_up_required"));
    assert_eq!(snapshot(&pool, id).await, before);

    // The approvals inbox verifies the passkey and says so.
    let verified = StepDecisionCommand {
        approved: true,
        step_up_verified: true,
        ..Default::default()
    };
    scope_org(
        w.org,
        w.store.decide_step_command(approver, id, step, verified),
    )
    .await
    .unwrap();
    // A rejection needs no step-up.
    let next = submitted.approval_steps[1].id;
    let rejected = scope_org(w.org, w.store.decide_step(second, id, next, false, None))
        .await
        .unwrap();
    assert_eq!(rejected.summary.status, OrgChangeStatus::Rejected);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_the_drafter_revises_and_resubmits_a_returned_request(pool: PgPool) {
    let w = world(&pool, "returned-revise", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let both = &[("org", &["view", "edit", "approve"][..])];
    let (approver, _) = person(&w, "approver", both).await;
    let id = draft(&w, drafter, None).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let step = submitted.approval_steps[0].id;
    let returned = scope_org(
        w.org,
        w.store
            .decide_step_command(approver, id, step, returning(Some("NEEDS_SUPPLEMENT"))),
    )
    .await
    .unwrap();
    assert_eq!(returned.summary.status, OrgChangeStatus::Returned);

    let before = snapshot(&pool, id).await;
    let patch = console_orgchange_adapter_postgres::DraftPatch {
        reason: Some("Rewritten by the approver".into()),
        ..Default::default()
    };
    let refused = scope_org(w.org, w.store.update_draft(approver, id, patch)).await;
    assert_eq!(code(refused), Some("org_change.refuse.not_drafter"));
    let refused = scope_org(w.org, w.store.submit(approver, id)).await;
    assert_eq!(code(refused), Some("org_change.refuse.not_drafter"));
    assert_eq!(snapshot(&pool, id).await, before);

    let resubmitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    assert_eq!(resubmitted.summary.status, OrgChangeStatus::InApproval);
}
