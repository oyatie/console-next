// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG18 integration tests for who may decide a routed step: a grant-holder step's
//! grant, heads who cannot decide, the assigned head, and delegated authority and the
//! KST dates it is in force.
#[path = "step_authority/scoped.rs"]
mod scoped;
#[path = "step_authority/support.rs"]
mod support;
#[path = "step_authority/tenant.rs"]
mod tenant;

use console_orgchange_adapter_postgres::{
    PgOrgChangeStore, StepDecisionScope, step_decision_facts_in_tx,
};
use console_orgchange_domain::{OrgChangeStatus, StepDecision};
use console_platform_request_context::scope_org;
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;
use support::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_grant_holder_step_is_decided_only_by_a_holder_of_its_grant(pool: PgPool) {
    let w = world(&pool, "grant-holder", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let pay = &[
        ("org", &["view", "approve"][..]),
        ("pay", &["view", "approve"][..]),
    ];
    let (payroll, _) = person(&w, "payroll", pay).await;
    policy(&w, &[("GRANT_HOLDER", Some("pay::approve"), None)]).await;
    let id = draft(&w, drafter, None).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let step = submitted.approval_steps[0].id;

    // Tenant-wide approval without the named grant neither lists nor decides the step.
    let facts = facts(&w, approver, id).await;
    assert!(!facts.decision.holds_permission);
    let before = snapshot(&pool, id).await;
    let refused = scope_org(w.org, w.store.decide_step(approver, id, step, true, None)).await;
    assert_eq!(code(refused), Some("org_change.refuse.missing_grant"));
    assert_eq!(snapshot(&pool, id).await, before);

    assert!(facts_of(&w, payroll, id).await);
    let approved = scope_org(w.org, w.store.decide_step(payroll, id, step, true, None))
        .await
        .unwrap();
    assert_eq!(approved.summary.status, OrgChangeStatus::Approved);

    // A grant key the access catalog does not offer refuses submit instead of routing
    // a step nobody can decide.
    policy(&w, &[("GRANT_HOLDER", Some("finance"), None)]).await;
    let unknown = draft(&w, drafter, None).await;
    let refused = scope_org(w.org, w.store.submit(drafter, unknown)).await;
    assert_eq!(code(refused), Some("approval_head_unresolved"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_assigned_head_decides_and_other_approvers_are_neither_offered_nor_admitted(
    pool: PgPool,
) {
    let w = world(&pool, "assigned-head", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (head, head_emp) = person(&w, "head", APPROVES).await;
    let unit = unit(&w, Some(head_emp), None).await;
    policy(&w, &[("ORG_UNIT_HEAD", None, None)]).await;
    let id = draft(&w, drafter, Some(unit)).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let step = &submitted.approval_steps[0];
    assert_eq!(step.assigned_user_id, Some(*head.as_uuid()));

    assert!(!facts_of(&w, approver, id).await);
    let before = snapshot(&pool, id).await;
    let refused = scope_org(
        w.org,
        w.store.decide_step(approver, id, step.id, true, None),
    )
    .await;
    assert_eq!(code(refused), Some("org_change.refuse.missing_grant"));
    assert_eq!(snapshot(&pool, id).await, before);

    assert!(facts_of(&w, head, id).await);
    let decided = scope_org(w.org, w.store.decide_step(head, id, step.id, true, None))
        .await
        .unwrap();
    assert_eq!(decided.summary.status, OrgChangeStatus::Approved);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_head_who_cannot_decide_leaves_the_step_to_every_approver(pool: PgPool) {
    let w = world(&pool, "head-cannot", RELEASED).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    // A head with no tenant-wide approval, and a head who drafts the change.
    let (_, ungranted_emp) = person(&w, "ungranted-head", &[]).await;
    let both = &[("org", &["view", "edit", "approve"][..])];
    let (drafting_head, drafting_emp) = person(&w, "drafting-head", both).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    policy(&w, &[("ORG_UNIT_HEAD", None, None)]).await;
    for (unit_head, by) in [(ungranted_emp, drafter), (drafting_emp, drafting_head)] {
        let unit = unit(&w, Some(unit_head), None).await;
        let id = draft(&w, by, Some(unit)).await;
        let submitted = scope_org(w.org, w.store.submit(by, id)).await.unwrap();
        let step = &submitted.approval_steps[0];
        assert_eq!(step.assigned_user_id, None);
        assert!(facts_of(&w, approver, id).await);
        let decided = scope_org(
            w.org,
            w.store.decide_step(approver, id, step.id, true, None),
        )
        .await
        .unwrap();
        assert_eq!(decided.summary.status, OrgChangeStatus::Approved);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_person_heading_unit_and_workplace_holds_only_the_first_step(pool: PgPool) {
    let w = world(&pool, "two-hats", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (head, head_emp) = person(&w, "head", APPROVES).await;
    let unit = unit(&w, Some(head_emp), Some(head_emp)).await;
    policy(
        &w,
        &[
            ("ORG_UNIT_HEAD", None, None),
            ("WORKPLACE_HEAD", None, None),
        ],
    )
    .await;
    let id = draft(&w, drafter, Some(unit)).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let steps = &submitted.approval_steps;
    assert_eq!(steps[0].assigned_user_id, Some(*head.as_uuid()));
    assert_eq!(steps[1].assigned_user_id, None);
    scope_org(
        w.org,
        w.store.decide_step(head, id, steps[0].id, true, None),
    )
    .await
    .unwrap();
    let decided = scope_org(
        w.org,
        w.store.decide_step(approver, id, steps[1].id, true, None),
    )
    .await
    .unwrap();
    assert_eq!(decided.summary.status, OrgChangeStatus::Approved);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_head_deactivated_after_submit_leaves_the_step_to_every_approver(pool: PgPool) {
    let w = world(&pool, "head-leaves", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (head, head_emp) = person(&w, "head", APPROVES).await;
    let unit = unit(&w, Some(head_emp), None).await;
    policy(&w, &[("ORG_UNIT_HEAD", None, None)]).await;
    let id = draft(&w, drafter, Some(unit)).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    assert_eq!(
        submitted.approval_steps[0].assigned_user_id,
        Some(*head.as_uuid())
    );
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(*head.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let step = submitted.approval_steps[0].id;
    let decided = scope_org(w.org, w.store.decide_step(approver, id, step, true, None))
        .await
        .unwrap();
    assert_eq!(decided.approval_steps[0].decision, StepDecision::Approved);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn authority_delegated_by_the_drafter_never_decides_their_request(pool: PgPool) {
    let w = world(&pool, "drafter-delegates", RELEASED).await;
    let both = &[("org", &["view", "edit", "approve"][..])];
    let (drafter, _) = person(&w, "drafter", both).await;
    let (head, head_emp) = person(&w, "head", &[]).await;
    delegate(&w, drafter, head).await;
    let unit = unit(&w, Some(head_emp), None).await;
    policy(&w, &[("ORG_UNIT_HEAD", None, None)]).await;
    let id = draft(&w, drafter, Some(unit)).await;
    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    let step = submitted.approval_steps[0].id;
    let before = snapshot(&pool, id).await;
    let refused = scope_org(w.org, w.store.decide_step(head, id, step, true, None)).await;
    assert_eq!(code(refused), Some("approval_delegation_sod_violation"));
    assert_eq!(snapshot(&pool, id).await, before);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn delegations_follow_the_kst_calendar_and_skip_deactivated_delegators(pool: PgPool) {
    let w = world(&pool, "delegation-dates", RELEASED).await;
    let (ended, _) = person(&w, "ended", APPROVES).await;
    let (upcoming, _) = person(&w, "upcoming", APPROVES).await;
    let (delegate_user, _) = person(&w, "delegate", &[]).await;
    // One delegation ended yesterday and one starts tomorrow, on the KST calendar.
    sqlx::query(
        "INSERT INTO approval_delegations (org_id, delegator_user_id, delegate_user_id, \
         valid_from, valid_to, reason, created_by) \
         SELECT $1, d.delegator, $4, k.today + d.starts, k.today + d.ends, d.reason, d.delegator \
         FROM (SELECT (now() AT TIME ZONE 'Asia/Seoul')::date AS today) k, \
              (VALUES ($2::uuid, -5, -1, 'Ended'), ($3::uuid, 1, 5, 'Upcoming')) \
              AS d(delegator, starts, ends, reason)",
    )
    .bind(*w.org.as_uuid())
    .bind(*ended.as_uuid())
    .bind(*upcoming.as_uuid())
    .bind(*delegate_user.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    // A session dated a day behind KST, and one a day ahead, cover every hour.
    for (zone, set_zone) in [
        (
            "Etc/GMT+12",
            "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET timezone TO %L', \
             current_database(), 'Etc/GMT+12'); END $$",
        ),
        (
            "Etc/GMT-14",
            "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET timezone TO %L', \
             current_database(), 'Etc/GMT-14'); END $$",
        ),
    ] {
        sqlx::query(set_zone).execute(&pool).await.unwrap();
        let store = PgOrgChangeStore::new(runtime_role_pool(&pool).await);
        let delegated = scope_org(w.org, store.has_active_org_change_delegation(delegate_user))
            .await
            .unwrap();
        assert!(
            !delegated,
            "a delegation outside its KST dates applied in {zone}"
        );
    }

    // A deactivated delegator delegates nothing and does not hide a valid delegation.
    let (gone, _) = person(&w, "gone", APPROVES).await;
    let (present, _) = person(&w, "present", APPROVES).await;
    let (cover, _) = person(&w, "cover", &[]).await;
    delegate(&w, present, cover).await;
    delegate(&w, gone, cover).await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(*gone.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let delegated = scope_org(w.org, w.store.has_active_org_change_delegation(cover))
        .await
        .unwrap();
    assert!(delegated);
}

async fn facts(
    w: &World,
    user: console_kernel_core::UserId,
    id: uuid::Uuid,
) -> console_orgchange_adapter_postgres::StepDecisionFacts {
    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let mut rows = step_decision_facts_in_tx(&mut tx, w.org, user, StepDecisionScope::Request(id))
        .await
        .unwrap();
    rows.pop().unwrap()
}

async fn facts_of(w: &World, user: console_kernel_core::UserId, id: uuid::Uuid) -> bool {
    facts(w, user, id).await.decision.holds_permission
}
