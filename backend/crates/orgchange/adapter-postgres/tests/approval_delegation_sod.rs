// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! PG18 integration tests enforcing separation of duties across delegated approvals.
#[path = "../../../../test-support/org_change_fixtures.rs"]
mod org_change_fixtures;
#[path = "../../../../test-support/person_fixtures.rs"]
mod person_fixtures;

use console_kernel_core::{OrgId, UserId};
use console_orgchange_adapter_postgres::{OrgChangeReleases, PgOrgChangeError, PgOrgChangeStore};
use console_orgchange_domain::StepDecision;
use console_platform_request_context::scope_org;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use sqlx::PgPool;
use uuid::Uuid;

async fn setup_two_step_request(
    pool: &PgPool,
    org: OrgId,
    admin: UserId,
    drafter: UserId,
) -> (PgOrgChangeStore, Uuid, Vec<Uuid>) {
    sqlx::query(
        "INSERT INTO tenant_setting_overrides(org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'approval.policy.org_structure', '\"route\"'::jsonb, $2, 'TEST')",
    )
    .bind(*org.as_uuid())
    .bind(*admin.as_uuid())
    .execute(pool)
    .await
    .unwrap();
    let policy_id: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_policies \
         (org_id, doc_class, version, default_step_business_days, allow_delegation, active, created_by) \
         VALUES ($1, 'org_structure', 1, 2, true, true, $2) RETURNING id",
    )
    .bind(*org.as_uuid())
    .bind(*admin.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    for order in [1_i32, 2_i32] {
        sqlx::query(
            "INSERT INTO approval_policy_steps \
             (org_id, policy_id, step_order, step_kind, resolver_kind, role_key) \
             VALUES ($1, $2, $3, 'APPROVE', 'GRANT_HOLDER', $4)",
        )
        .bind(*org.as_uuid())
        .bind(policy_id)
        .bind(order)
        .bind("org::approve")
        .execute(pool)
        .await
        .unwrap();
    }
    let region: Uuid = sqlx::query_scalar(
        "INSERT INTO regions (org_id, name) VALUES ($1, 'Delegation Region') RETURNING id",
    )
    .bind(*org.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    let req_id: Uuid = sqlx::query_scalar(
        "INSERT INTO org_change_requests \
         (org_id, code, kind, status, target_kind, target_ref, target_label, \
          effective_date, reason, proposal, drafted_by, idempotency_key, request_fingerprint) \
         VALUES ($1, 'OC-2026-4401', 'REORG', 'DRAFT', 'REGION', $2, 'Delegation Region', \
                 CURRENT_DATE + 7, 'Delegation SoD test', '[]'::jsonb, $3, $4, repeat('c', 64)) \
         RETURNING id",
    )
    .bind(*org.as_uuid())
    .bind(region.to_string())
    .bind(*drafter.as_uuid())
    .bind(Uuid::new_v4().to_string())
    .fetch_one(pool)
    .await
    .unwrap();
    let store =
        PgOrgChangeStore::new(runtime_role_pool(pool).await).with_releases(OrgChangeReleases {
            returns: true,
            policies: true,
        });
    let submitted = scope_org(org, store.submit(drafter, req_id)).await.unwrap();
    let step_ids = submitted.approval_steps.iter().map(|s| s.id).collect();
    (store, req_id, step_ids)
}

async fn insert_delegation(pool: &PgPool, org: OrgId, delegator: UserId, delegate: UserId) {
    sqlx::query(
        "INSERT INTO approval_delegations \
         (org_id, delegator_user_id, delegate_user_id, valid_from, valid_to, reason, created_by) \
         VALUES ($1, $2, $3, CURRENT_DATE, CURRENT_DATE + 5, 'Out of office', $2)",
    )
    .bind(*org.as_uuid())
    .bind(*delegator.as_uuid())
    .bind(*delegate.as_uuid())
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn delegation_sod_refuses_drafter_and_prior_step_decider(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "delegation-sod").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let approver = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "approver").await;
    let other_approver = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "other-approver").await;
    let del_drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "del-drafter").await;
    let del_approver = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "del-approver").await;
    for user in [
        admin,
        drafter,
        approver,
        other_approver,
        del_drafter,
        del_approver,
    ] {
        person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    }
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit", "approve"]).await;
    org_change_fixtures::grant_org_approve(&pool, approver).await;
    org_change_fixtures::grant_org_approve(&pool, other_approver).await;
    insert_delegation(&pool, org, drafter, del_drafter).await;
    insert_delegation(&pool, org, approver, del_approver).await;

    let (store, req_id, steps) = setup_two_step_request(&pool, org, admin, drafter).await;

    // 1. Delegator is the drafter -> delegate must be refused.
    let err1 = scope_org(
        org,
        store.decide_step(del_drafter, req_id, steps[0], true, None),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err1, PgOrgChangeError::Domain(ref e) if e.code == Some("approval_delegation_sod_violation")),
        "expected approval_delegation_sod_violation, got {err1:?}"
    );

    // 2. Approver decides step 1 directly -> delegate acting for approver refused on step 2.
    let step1 = scope_org(
        org,
        store.decide_step(approver, req_id, steps[0], true, None),
    )
    .await
    .unwrap();
    assert_eq!(step1.approval_steps[0].decision, StepDecision::Approved);

    let err2 = scope_org(
        org,
        store.decide_step(del_approver, req_id, steps[1], true, None),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err2, PgOrgChangeError::Domain(ref e) if e.code == Some("approval_delegation_sod_violation")),
        "expected approval_delegation_sod_violation, got {err2:?}"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn delegator_cannot_decide_step_after_delegate_decided_prior_step(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "delegation-sod-rev").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let approver = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "approver").await;
    let delegate = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "delegate").await;
    for user in [admin, drafter, approver, delegate] {
        person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    }
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit"]).await;
    org_change_fixtures::grant_org_approve(&pool, approver).await;
    insert_delegation(&pool, org, approver, delegate).await;

    let (store, req_id, steps) = setup_two_step_request(&pool, org, admin, drafter).await;

    let step1 = scope_org(
        org,
        store.decide_step(delegate, req_id, steps[0], true, None),
    )
    .await
    .unwrap();
    assert_eq!(step1.approval_steps[0].decision, StepDecision::Approved);
    assert_eq!(
        step1.approval_steps[0].acted_as_delegate_for,
        Some(*approver.as_uuid())
    );
    // A delegate acting on temporary authority is never eligible for a sole-holder exception.
    assert!(step1.sole_holder_decision.is_none());
    // The trail names whose authority the delegate decided on.
    let reason: String = sqlx::query_scalar(
        "SELECT reason FROM org_change_events WHERE request_id = $1 AND action = 'step.decide'",
    )
    .bind(req_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        reason,
        format!("org::approve:APPROVED:delegate_for={approver}")
    );
    let after: serde_json::Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE target_id = $1 AND action = 'org_change.step.decide'",
    )
    .bind(steps[0].to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        after["acted_as_delegate_for"],
        serde_json::json!(approver.as_uuid())
    );

    // Approver whose delegate decided step 1 cannot directly decide step 2 on the same document.
    let err = scope_org(
        org,
        store.decide_step(approver, req_id, steps[1], true, None),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, PgOrgChangeError::Domain(ref e) if e.code == Some("org_change_sod_violation")),
        "expected org_change_sod_violation, got {err:?}"
    );
}
