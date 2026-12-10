// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG18 DB tests for versioned approval policies and delegation safety invariants.

mod settings_support;

use console_kernel_core::{OrgId, UserId};
use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use console_settings_adapter_postgres::{
    create_delegation, list_active_policies, revoke_delegation, save_policy_version,
};
use console_settings_domain::approval_policy::{
    ApprovalDelegationInput, ApprovalDocClass, ApprovalDueMode, ApprovalPolicySpec,
    ApprovalPolicyStepSpec, ApprovalResolverKind, ApprovalStepKind, CoHeadRule,
};
use settings_support::{audit, code};
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

async fn seed_user(pool: &PgPool, org: OrgId, email: &str) -> UserId {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, org_id, email, password_hash, is_active, display_name)
         VALUES ($1, $2, $3, 'test-hash', true, $3)",
    )
    .bind(id)
    .bind(org.as_uuid())
    .bind(email)
    // rls-arming: ok test fixture seeds users as owner
    .execute(pool)
    .await
    .unwrap();
    UserId::from_uuid(id)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn approval_policy_versions_and_delegation_safety(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "approval-policies").await;
    let delegator = seed_user(&pool, org, "delegator@example.test").await;
    let delegate = seed_user(&pool, org, "delegate@example.test").await;
    let rt = runtime_role_pool(&pool).await;
    let today: Date = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Save v1 with GRANT_HOLDER and ORG_UNIT_HEAD steps.
    let v1 = save_policy_version(
        &rt,
        org,
        admin,
        ApprovalPolicySpec {
            doc_class: ApprovalDocClass::OrgStructure,
            due_mode: ApprovalDueMode::BusinessDays,
            default_step_business_days: 3,
            allow_return: true,
            allow_delegation: false,
            steps: vec![
                ApprovalPolicyStepSpec {
                    step_order: 1,
                    step_kind: ApprovalStepKind::Approve,
                    resolver_kind: ApprovalResolverKind::OrgUnitHead,
                    role_key: None,
                    user_id: None,
                    business_days_override: None,
                    allow_acting_head: true,
                    co_head_rule: CoHeadRule::Any,
                },
                ApprovalPolicyStepSpec {
                    step_order: 2,
                    step_kind: ApprovalStepKind::Approve,
                    resolver_kind: ApprovalResolverKind::GrantHolder,
                    role_key: Some("org_change_approve".into()),
                    user_id: None,
                    business_days_override: Some(5),
                    allow_acting_head: false,
                    co_head_rule: CoHeadRule::All,
                },
            ],
        },
        audit(),
    )
    .await
    .unwrap();
    assert_eq!(v1.version, 1);
    assert_eq!(v1.steps.len(), 2);
    assert_eq!(v1.steps[1].resolver_kind, ApprovalResolverKind::GrantHolder);

    // Delegation creation is refused while allow_delegation = false on org_structure.
    let blocked_class = create_delegation(
        &rt,
        org,
        delegator,
        ApprovalDelegationInput {
            delegator_user_id: *delegator.as_uuid(),
            delegate_user_id: *delegate.as_uuid(),
            doc_classes: Some(vec![ApprovalDocClass::OrgStructure]),
            valid_from: today,
            valid_to: today + Duration::days(3),
            reason: "Trip".into(),
        },
        audit(),
    )
    .await;
    assert_eq!(code(blocked_class), "approval_delegation_disabled");

    // Wildcard delegation is also refused while any active policy disables delegation.
    let blocked_all = create_delegation(
        &rt,
        org,
        delegator,
        ApprovalDelegationInput {
            delegator_user_id: *delegator.as_uuid(),
            delegate_user_id: *delegate.as_uuid(),
            doc_classes: None,
            valid_from: today,
            valid_to: today + Duration::days(3),
            reason: "Trip".into(),
        },
        audit(),
    )
    .await;
    assert_eq!(code(blocked_all), "approval_delegation_disabled");

    // Save v2 re-enabling delegation; version increments and v1 deactivates.
    let v2 = save_policy_version(
        &rt,
        org,
        admin,
        ApprovalPolicySpec {
            doc_class: ApprovalDocClass::OrgStructure,
            due_mode: ApprovalDueMode::BusinessDays,
            default_step_business_days: 3,
            allow_return: true,
            allow_delegation: true,
            steps: vec![],
        },
        audit(),
    )
    .await
    .unwrap();
    assert_eq!(v2.version, 2);
    let listed = list_active_policies(&rt, org).await.unwrap();
    let org_pol = listed
        .iter()
        .find(|p| p.doc_class == ApprovalDocClass::OrgStructure)
        .unwrap();
    assert_eq!(org_pol.version, 2);

    // Non-delegator actor cannot delegate someone else's authority to themselves.
    let self_grant = create_delegation(
        &rt,
        org,
        delegate,
        ApprovalDelegationInput {
            delegator_user_id: *delegator.as_uuid(),
            delegate_user_id: *delegate.as_uuid(),
            doc_classes: Some(vec![ApprovalDocClass::OrgStructure]),
            valid_from: today,
            valid_to: today + Duration::days(2),
            reason: "Unauthorized".into(),
        },
        audit(),
    )
    .await;
    assert_eq!(code(self_grant), "approval_delegation_self_grant");

    // Backdated delegation is refused.
    let backdated = create_delegation(
        &rt,
        org,
        delegator,
        ApprovalDelegationInput {
            delegator_user_id: *delegator.as_uuid(),
            delegate_user_id: *delegate.as_uuid(),
            doc_classes: Some(vec![ApprovalDocClass::OrgStructure]),
            valid_from: today - Duration::days(1),
            valid_to: today + Duration::days(2),
            reason: "Past".into(),
        },
        audit(),
    )
    .await;
    assert_eq!(code(backdated), "approval_delegation_backdated");

    // Unknown delegate_user_id is refused.
    let unknown_user = create_delegation(
        &rt,
        org,
        delegator,
        ApprovalDelegationInput {
            delegator_user_id: *delegator.as_uuid(),
            delegate_user_id: Uuid::new_v4(),
            doc_classes: Some(vec![ApprovalDocClass::OrgStructure]),
            valid_from: today,
            valid_to: today + Duration::days(2),
            reason: "Missing user".into(),
        },
        audit(),
    )
    .await;
    assert_eq!(code(unknown_user), "approval_delegation_user_not_found");

    // Valid delegation creates and can be revoked by delegator.
    let created = create_delegation(
        &rt,
        org,
        delegator,
        ApprovalDelegationInput {
            delegator_user_id: *delegator.as_uuid(),
            delegate_user_id: *delegate.as_uuid(),
            doc_classes: Some(vec![ApprovalDocClass::OrgStructure]),
            valid_from: today,
            valid_to: today + Duration::days(2),
            reason: "Planned leave".into(),
        },
        audit(),
    )
    .await
    .unwrap();
    let revoked = revoke_delegation(&rt, org, delegator, created.id, false, audit())
        .await
        .unwrap();
    assert!(revoked.revoked_at.is_some());
}
