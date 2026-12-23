// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! PG18 integration tests for org-change policy routing, multi-round resubmission
//! after RETURNED under a shorter policy, and head/grant-holder resolver fidelity.
#[path = "../../../../test-support/org_change_fixtures.rs"]
mod org_change_fixtures;
#[path = "../../../../test-support/person_fixtures.rs"]
mod person_fixtures;
#[path = "approval_policy_flow/setup_dated.rs"]
mod setup_dated;
#[path = "approval_policy_flow/waiting_on.rs"]
mod waiting_on;

use console_kernel_core::{OrgId, UserId};
use console_orgchange_adapter_postgres::{OrgChangeReleases, PgOrgChangeError, PgOrgChangeStore};
use console_orgchange_domain::{OrgChangeStatus, StepDecision, StepDecisionCommand};
use console_platform_request_context::scope_org;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

async fn enable_org_routing(pool: &PgPool, org: OrgId, actor: UserId) {
    sqlx::query(
        "INSERT INTO tenant_setting_overrides(org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'approval.policy.org_structure', '\"route\"'::jsonb, $2, 'TEST')",
    )
    .bind(*org.as_uuid())
    .bind(*actor.as_uuid())
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_draft(
    pool: &PgPool,
    org: OrgId,
    drafter: UserId,
    target_kind: &str,
    target_ref: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO org_change_requests \
         (org_id, code, kind, status, target_kind, target_ref, target_label, \
          effective_date, reason, proposal, drafted_by, idempotency_key, request_fingerprint) \
         VALUES ($1, $2, 'REORG', 'DRAFT', $3, $4, 'Target', \
                 CURRENT_DATE + 7, 'Policy test', '[]'::jsonb, $5, $6, repeat('b', 64)) \
         RETURNING id",
    )
    .bind(*org.as_uuid())
    .bind(format!(
        "OC-2026-{:04}",
        (Uuid::new_v4().as_u128() % 9000) + 1000
    ))
    .bind(target_kind)
    .bind(target_ref)
    .bind(*drafter.as_uuid())
    .bind(Uuid::new_v4().to_string())
    .fetch_one(pool)
    .await
    .unwrap()
}

type PolicyStepSpec<'a> = (&'a str, Option<&'a str>, Option<Uuid>, bool, &'a str);

async fn seed_policy(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    version: i32,
    steps: &[PolicyStepSpec<'_>],
) -> Uuid {
    sqlx::query(
        "UPDATE approval_policies SET active = false WHERE org_id = $1 AND doc_class = 'org_structure'",
    )
    .bind(*org.as_uuid())
    .execute(pool)
    .await
    .unwrap();
    let policy_id: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_policies \
         (org_id, doc_class, version, default_step_business_days, allow_delegation, active, created_by) \
         VALUES ($1, 'org_structure', $2, 2, true, true, $3) RETURNING id",
    )
    .bind(*org.as_uuid())
    .bind(version)
    .bind(*actor.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    for (idx, (resolver, role_key, user_id, allow_acting, co_head_rule)) in steps.iter().enumerate()
    {
        sqlx::query(
            "INSERT INTO approval_policy_steps \
             (org_id, policy_id, step_order, step_kind, resolver_kind, role_key, user_id, \
              allow_acting_head, co_head_rule) \
             VALUES ($1, $2, $3, 'APPROVE', $4, $5, $6, $7, $8)",
        )
        .bind(*org.as_uuid())
        .bind(policy_id)
        .bind(i32::try_from(idx + 1).unwrap())
        .bind(resolver)
        .bind(role_key)
        .bind(user_id)
        .bind(allow_acting)
        .bind(co_head_rule)
        .execute(pool)
        .await
        .unwrap();
    }
    policy_id
}

async fn released(pool: &PgPool) -> PgOrgChangeStore {
    PgOrgChangeStore::new(runtime_role_pool(pool).await).with_releases(OrgChangeReleases {
        returns: true,
        policies: true,
    })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn returned_resubmission_replaces_active_route_under_shorter_policy(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "resubmit-shorter").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let checker = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "checker").await;
    for user in [admin, drafter, checker] {
        person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    }
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit"]).await;
    org_change_fixtures::grant_org_approve(&pool, checker).await;
    enable_org_routing(&pool, org, admin).await;
    seed_policy(
        &pool,
        org,
        admin,
        1,
        &[
            ("GRANT_HOLDER", Some("org::approve"), None, true, "ANY"),
            ("GRANT_HOLDER", Some("org::approve"), None, true, "ANY"),
        ],
    )
    .await;

    let store = released(&pool).await;
    let region: Uuid = sqlx::query_scalar(
        "INSERT INTO regions (org_id, name) VALUES ($1, 'Region A') RETURNING id",
    )
    .bind(*org.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    let req_id = insert_draft(&pool, org, drafter, "REGION", &region.to_string()).await;

    let submitted = scope_org(org, store.submit(drafter, req_id)).await.unwrap();
    assert_eq!(submitted.summary.status, OrgChangeStatus::InApproval);
    assert_eq!(submitted.approval_steps.len(), 2);

    let returned = scope_org(
        org,
        store.decide_step_command(
            checker,
            req_id,
            submitted.approval_steps[0].id,
            StepDecisionCommand {
                approved: false,
                returned: true,
                memo: Some("Need clarification".into()),
                reason_code: Some("NEEDS_SUPPLEMENT".into()),
                ..Default::default()
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(returned.summary.status, OrgChangeStatus::Returned);

    // Replace active policy with a shorter 1-step route before resubmission.
    seed_policy(
        &pool,
        org,
        admin,
        2,
        &[("GRANT_HOLDER", Some("org::approve"), None, true, "ANY")],
    )
    .await;

    let resubmitted = scope_org(org, store.submit(drafter, req_id)).await.unwrap();
    assert_eq!(resubmitted.summary.status, OrgChangeStatus::InApproval);
    assert_eq!(resubmitted.approval_steps.len(), 1);
    assert_eq!(
        resubmitted.approval_steps[0].decision,
        StepDecision::Pending
    );

    // Round 1 history stays intact while round 2 has zero orphaned pending steps.
    let round1_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM org_change_approval_steps WHERE request_id = $1 AND round = 1",
    )
    .bind(req_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(round1_count, 2);

    let approved = scope_org(
        org,
        store.decide_step(
            checker,
            req_id,
            resubmitted.approval_steps[0].id,
            true,
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(approved.summary.status, OrgChangeStatus::Approved);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn configured_head_and_grant_holder_resolvers_have_no_executive_fallback(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "resolvers").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let primary_user = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "primary").await;
    let acting_user = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "acting").await;
    let (primary_emp, _) = person_fixtures::bind_user_to_distinct_person(&pool, primary_user).await;
    let (acting_emp, _) = person_fixtures::bind_user_to_distinct_person(&pool, acting_user).await;
    person_fixtures::bind_user_to_distinct_person(&pool, drafter).await;
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit"]).await;
    // An acting head who can approve is routed the step; one who cannot is skipped.
    org_change_fixtures::grant_org_approve(&pool, acting_user).await;
    enable_org_routing(&pool, org, admin).await;

    let entity = Uuid::new_v4();
    let workplace = Uuid::new_v4();
    sqlx::query("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')")
        .bind(*org.as_uuid()).bind(entity).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$3,true,'MIGRATION')")
        .bind(*org.as_uuid()).bind(workplace).bind(entity).execute(&pool).await.unwrap();
    let unit_id: Uuid =
        sqlx::query_scalar("INSERT INTO org_units (org_id) VALUES ($1) RETURNING id")
            .bind(*org.as_uuid())
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) VALUES ($1,$2,1,$3,$4,$5,$6,'{}')")
        .bind(*org.as_uuid()).bind(unit_id).bind(Uuid::new_v4()).bind(*admin.as_uuid())
        .bind(vec![0_u8; 32]).bind(json!({ "name": "Eng", "kind": "department", "status": "active" }))
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,valid_from,change_mode,command_id) VALUES ($1,$2,$3,$4,'2026-01-01','MIGRATION',$5)")
        .bind(*org.as_uuid()).bind(unit_id).bind(entity).bind(workplace).bind(Uuid::new_v4())
        .execute(&pool).await.unwrap();

    let primary_appt: Uuid = sqlx::query_scalar(
        "INSERT INTO org_unit_head_appointments \
         (org_id, target_kind, target_id, employee_id, head_role, valid_from, created_by) \
         VALUES ($1, 'ORG_UNIT', $2, $3, 'PRIMARY', CURRENT_DATE, $4) RETURNING id",
    )
    .bind(*org.as_uuid())
    .bind(unit_id)
    .bind(primary_emp)
    .bind(*admin.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO org_unit_head_appointments \
         (org_id, target_kind, target_id, employee_id, head_role, acting_for_appointment_id, valid_from, valid_to, created_by) \
         VALUES ($1, 'ORG_UNIT', $2, $3, 'ACTING', $4, CURRENT_DATE, CURRENT_DATE + 7, $5)",
    )
    .bind(*org.as_uuid())
    .bind(unit_id)
    .bind(acting_emp)
    .bind(primary_appt)
    .bind(*admin.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    // Someone holds the grant the second step names, or nobody could decide it.
    let payroll = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "payroll").await;
    person_fixtures::bind_user_to_distinct_person(&pool, payroll).await;
    org_change_fixtures::grant_org_approve(&pool, payroll).await;
    org_change_fixtures::grant_levels(&pool, payroll, "pay", &["view", "approve"]).await;
    // Policy with ORG_UNIT_HEAD (acting allowed) + GRANT_HOLDER (finance).
    seed_policy(
        &pool,
        org,
        admin,
        1,
        &[
            ("ORG_UNIT_HEAD", None, None, true, "ANY"),
            ("GRANT_HOLDER", Some("pay::approve"), None, true, "ANY"),
        ],
    )
    .await;
    let store = released(&pool).await;
    let req_id = insert_draft(&pool, org, drafter, "ORG_UNIT", &unit_id.to_string()).await;
    let submitted = scope_org(org, store.submit(drafter, req_id)).await.unwrap();
    assert_eq!(submitted.approval_steps.len(), 2);
    assert_eq!(submitted.approval_steps[0].role_key, "org_unit_head");
    assert_eq!(
        submitted.approval_steps[0].assigned_user_id,
        Some(*acting_user.as_uuid())
    );
    assert_eq!(submitted.approval_steps[1].role_key, "pay::approve");

    // GRANT_HOLDER with NULL role_key must fail closed (no silent 'executive' fallback).
    seed_policy(
        &pool,
        org,
        admin,
        2,
        &[("GRANT_HOLDER", None, None, true, "ANY")],
    )
    .await;
    let req2 = insert_draft(&pool, org, drafter, "ORG_UNIT", &unit_id.to_string()).await;
    let err = scope_org(org, store.submit(drafter, req2))
        .await
        .unwrap_err();
    assert!(
        matches!(err, PgOrgChangeError::Domain(ref e) if e.code == Some("approval_head_unresolved")),
        "expected approval_head_unresolved, got {err:?}"
    );
}
