// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG18 DB tests for versioned approval policies and delegation safety invariants.

mod settings_support;

use console_kernel_core::OrgId;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn approval_policy_versions_and_delegation_safety(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "approval-policies").await;
    let delegator = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "delegator").await;
    let delegate = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "delegate").await;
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
        None,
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
        None,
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

    // Nobody but the delegator delegates their authority, to themselves or anyone.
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
    assert_eq!(code(self_grant), "approval_delegation_not_delegator");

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

    // Tenant erase succeeds with populated head appointments, policies, steps, and delegations.
    // rls-arming: ok owner-pool fixture seed
    let emp_id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees \
         (org_id, company, name, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'ACME', 'Head', 'erase-fixture.xlsx', 'People', 1, 'erase-head-1') RETURNING id",
    )
    .bind(org.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    // rls-arming: ok owner-pool fixture seed
    sqlx::query(
        "INSERT INTO org_unit_head_appointments \
         (org_id, target_kind, target_id, employee_id, head_role, valid_from, created_by) \
         VALUES ($1, 'ORG_UNIT', $2, $3, 'PRIMARY', $4, $5)",
    )
    .bind(org.as_uuid())
    .bind(Uuid::new_v4())
    .bind(emp_id)
    .bind(today)
    .bind(admin.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    // rls-arming: ok owner-pool platform maintenance
    sqlx::query("UPDATE organizations SET status = 'ARCHIVED' WHERE id = $1")
        .bind(org.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    // rls-arming: ok owner-pool platform maintenance
    let outcome: String = sqlx::query_scalar("SELECT platform_force_remove_organization($1)")
        .bind(org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(outcome, "removed");
}

/// What the org-structure policy says now (`routes`) and once live (`configured`).
async fn org_structure_routes(
    store: &console_settings_adapter_postgres::PgSettingsStore,
    org: OrgId,
) -> (bool, bool) {
    use console_settings_adapter_postgres::{
        PgSettingsError, approval_route_configured_in_tx, approval_routes_in_tx,
    };
    let key = console_settings_domain::SettingKey::ApprovalPolicyOrgStructure;
    console_platform_db::with_org_conn::<_, _, PgSettingsError>(store.pool(), org, move |tx| {
        Box::pin(async move {
            Ok((
                approval_routes_in_tx(tx.as_mut(), org, key).await?,
                approval_route_configured_in_tx(tx.as_mut(), org, key).await?,
            ))
        })
    })
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nothing_routes_in_setup_and_the_configured_route_holds_from_go_live(pool: PgPool) {
    let (actor, store) = settings_support::tenant(&pool).await;
    // rls-arming: ok owner-only fixture; the reads below run as the runtime role.
    sqlx::query("INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) VALUES ($1, 'approval.policy.org_structure', '\"route\"', $2, 'TEST')")
        .bind(actor.org.as_uuid())
        .bind(actor.user.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    // Setup (owner): no policy is a blocker before go-live; the go-live preview still reads the route.
    assert_eq!(org_structure_routes(&store, actor.org).await, (false, true));
    settings_support::go_live(&pool, actor).await;
    assert_eq!(org_structure_routes(&store, actor.org).await, (true, true));
}
