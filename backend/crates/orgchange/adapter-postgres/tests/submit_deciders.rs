// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG18 integration tests for submit refusing an approval step nobody can decide, naming
//! it, with a solo administrator deciding alone through the sole-holder fallback as the
//! one way past.
#[path = "step_authority/support.rs"]
mod support;

use console_orgchange_adapter_postgres::PgOrgChangeError;
use console_orgchange_domain::OrgChangeStatus;
use console_platform_request_context::scope_org;
use serde_json::json;
use sqlx::PgPool;
use support::*;

/// The seeded administrator leaves, so only the accounts a test adds can decide.
async fn without_admin(w: &World) {
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(*w.admin.as_uuid())
        .execute(&w.pool)
        .await
        .unwrap();
}

fn message(result: Result<impl std::fmt::Debug, PgOrgChangeError>) -> String {
    match result {
        Err(PgOrgChangeError::Domain(e)) => e.message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_grant_nobody_holds_refuses_submit_naming_the_step(pool: PgPool) {
    let w = world(&pool, "grant-nobody-holds", RELEASED).await;
    without_admin(&w).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    policy(&w, &[("GRANT_HOLDER", Some("pay::approve"), None)]).await;
    let id = draft(&w, drafter, None).await;
    let before = snapshot(&pool, id).await;
    let refused = scope_org(w.org, w.store.submit(drafter, id)).await;
    assert!(message(refused).contains("step 1 (pay::approve)"));
    let refused = scope_org(w.org, w.store.submit(drafter, id)).await;
    assert_eq!(code(refused), Some("approval_step_undecidable"));
    assert_eq!(
        snapshot(&pool, id).await,
        before,
        "a refused submit writes nothing"
    );

    support::org_change_fixtures::grant_levels(&pool, approver, "pay", &["view", "approve"]).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    assert_eq!(submitted.summary.status, OrgChangeStatus::InApproval);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_solo_administrator_submits_to_decide_alone_unless_the_tenant_refuses_it(pool: PgPool) {
    let w = world(&pool, "solo-admin", RELEASED).await;
    without_admin(&w).await;
    let both = &[("org", &["view", "edit", "approve"][..])];
    let (solo, _) = person(&w, "solo", both).await;
    // The built-in chain: every step falls to an approver, and only the drafter is one.
    let alone = draft(&w, solo, None).await;
    let submitted = scope_org(w.org, w.store.submit(solo, alone)).await.unwrap();
    assert_eq!(submitted.summary.status, OrgChangeStatus::InApproval);

    setting(
        &pool,
        w.org,
        w.admin,
        "authz.sole_holder.mode",
        json!("refuse"),
    )
    .await;
    let refused = draft(&w, solo, None).await;
    let before = snapshot(&pool, refused).await;
    let result = scope_org(w.org, w.store.submit(solo, refused)).await;
    assert_eq!(code(result), Some("approval_step_undecidable"));
    assert_eq!(snapshot(&pool, refused).await, before);
}

/// Under the `refuse` mode each step is checked alone, so a route with more steps than
/// other deciders still submits and stops once its one approver has decided a step; its
/// drafter withdraws it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_route_with_more_steps_than_deciders_stalls_and_its_drafter_withdraws_it(pool: PgPool) {
    let w = world(&pool, "refuse-stall", RELEASED).await;
    without_admin(&w).await;
    setting(
        &pool,
        w.org,
        w.admin,
        "authz.sole_holder.mode",
        json!("refuse"),
    )
    .await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let id = draft(&w, drafter, None).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let steps = &submitted.approval_steps;
    assert!(
        steps.len() > 1,
        "the built-in chain has more steps than approvers"
    );
    scope_org(
        w.org,
        w.store.decide_step(approver, id, steps[0].id, true, None),
    )
    .await
    .unwrap();
    let stalled = scope_org(
        w.org,
        w.store.decide_step(approver, id, steps[1].id, true, None),
    )
    .await;
    assert_eq!(code(stalled), Some("org_change_sod_violation"));

    let withdrawn = scope_org(
        w.org,
        w.store
            .cancel(drafter, id, "No second approver".into(), false),
    )
    .await
    .unwrap();
    assert_eq!(withdrawn.summary.status, OrgChangeStatus::Cancelled);
}

async fn set_active(pool: &PgPool, user: console_kernel_core::UserId, active: bool) {
    sqlx::query("UPDATE users SET is_active = $2 WHERE id = $1")
        .bind(*user.as_uuid())
        .bind(active)
        .execute(pool)
        .await
        .unwrap();
}

/// A head assigned a step who leaves after submit drops out, and the step falls to every
/// approver; with no approver left nobody can decide it, and its drafter withdraws it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_whose_assigned_approver_left_is_withdrawn_by_its_drafter(pool: PgPool) {
    let w = world(&pool, "assigned-left", RELEASED).await;
    without_admin(&w).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (head, head_emp) = person(&w, "head", APPROVES).await;
    let unit = unit(&w, Some(head_emp), None).await;
    policy(&w, &[("ORG_UNIT_HEAD", None, None)]).await;
    let submit = async || {
        let id = draft(&w, drafter, Some(unit)).await;
        let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
        assert_eq!(
            submitted.approval_steps[0].assigned_user_id,
            Some(*head.as_uuid())
        );
        (id, submitted.approval_steps[0].id)
    };
    let (id, step) = submit().await;
    set_active(&pool, head, false).await;
    let stalled = scope_org(w.org, w.store.decide_step(head, id, step, true, None)).await;
    assert!(stalled.is_err(), "a head who has left decided: {stalled:?}");
    let withdrawn = scope_org(
        w.org,
        w.store
            .cancel(drafter, id, "The head has left".into(), false),
    )
    .await
    .unwrap();
    assert_eq!(withdrawn.summary.status, OrgChangeStatus::Cancelled);

    let (approver, _) = person(&w, "approver", APPROVES).await;
    set_active(&pool, head, true).await;
    let (id, step) = submit().await;
    set_active(&pool, head, false).await;
    let decided = scope_org(w.org, w.store.decide_step(approver, id, step, true, None))
        .await
        .unwrap();
    assert_eq!(decided.summary.status, OrgChangeStatus::Approved);
}

/// A named approver who leaves after submit drops out, and the step falls to every approver;
/// with no approver left nobody can decide it, and its drafter withdraws it, or, once the
/// drafter has left too, whoever administers org changes does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_whose_named_approver_left_is_withdrawn_by_its_drafter_or_an_administrator(
    pool: PgPool,
) {
    let w = world(&pool, "named-left", RELEASED).await;
    without_admin(&w).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (named, _) = person(&w, "named", APPROVES).await;
    let (ops, _) = person(&w, "ops", DRAFTS).await;
    let unit = unit(&w, None, None).await;
    policy(&w, &[("NAMED_USER", None, Some(*named.as_uuid()))]).await;
    let submit = async || {
        set_active(&pool, named, true).await;
        let id = draft(&w, drafter, Some(unit)).await;
        let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
        assert_eq!(
            submitted.approval_steps[0].assigned_user_id,
            Some(*named.as_uuid())
        );
        set_active(&pool, named, false).await;
        let step = submitted.approval_steps[0].id;
        let stalled = scope_org(w.org, w.store.decide_step(named, id, step, true, None)).await;
        assert!(
            stalled.is_err(),
            "a named approver who left decided: {stalled:?}"
        );
        (id, step)
    };

    let (id, _) = submit().await;
    let withdrawn = scope_org(
        w.org,
        w.store
            .cancel(drafter, id, "The named approver left".into(), false),
    )
    .await
    .unwrap();
    assert_eq!(withdrawn.summary.status, OrgChangeStatus::Cancelled);

    let (id, _) = submit().await;
    set_active(&pool, drafter, false).await;
    let withdrawn = scope_org(
        w.org,
        w.store
            .cancel(ops, id, "Approver and drafter have left".into(), false),
    )
    .await
    .unwrap();
    assert_eq!(withdrawn.summary.status, OrgChangeStatus::Cancelled);
    assert_eq!(withdrawn.events.last().unwrap().actor, *ops.as_uuid());
    set_active(&pool, drafter, true).await;

    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (id, step) = submit().await;
    let decided = scope_org(w.org, w.store.decide_step(approver, id, step, true, None))
        .await
        .unwrap();
    assert_eq!(decided.summary.status, OrgChangeStatus::Approved);
}
