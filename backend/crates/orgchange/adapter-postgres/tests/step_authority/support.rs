// SPDX-License-Identifier: LicenseRef-Proprietary
//! A tenant routing org changes, its people and grants, and the read-backs the
//! step-authority tests assert on.
#![allow(dead_code)]
#[path = "../../../../../test-support/org_change_fixtures.rs"]
pub mod org_change_fixtures;
#[path = "../../../../../test-support/person_fixtures.rs"]
pub mod person_fixtures;

use console_kernel_core::{OrgId, UserId};
use console_orgchange_adapter_postgres::{OrgChangeReleases, PgOrgChangeError, PgOrgChangeStore};
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub const RELEASED: OrgChangeReleases = OrgChangeReleases {
    returns: true,
    policies: true,
};

pub struct World {
    pub pool: PgPool,
    pub org: OrgId,
    pub admin: UserId,
    pub store: PgOrgChangeStore,
}

/// A tenant that routes org changes, with the given releases on.
pub async fn world(pool: &PgPool, tag: &str, releases: OrgChangeReleases) -> World {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(pool, *org.as_uuid(), tag).await;
    person_fixtures::bind_user_to_distinct_person(pool, admin).await;
    setting(
        pool,
        org,
        admin,
        "approval.policy.org_structure",
        json!("route"),
    )
    .await;
    let store = PgOrgChangeStore::new(runtime_role_pool(pool).await).with_releases(releases);
    World {
        pool: pool.clone(),
        org,
        admin,
        store,
    }
}

pub async fn setting(pool: &PgPool, org: OrgId, actor: UserId, key: &str, value: Value) {
    sqlx::query(
        "INSERT INTO tenant_setting_overrides(org_id, key, value, set_by, reason_code) \
         VALUES ($1, $2, $3, $4, 'TEST')",
    )
    .bind(*org.as_uuid())
    .bind(key)
    .bind(value)
    .bind(*actor.as_uuid())
    .execute(pool)
    .await
    .unwrap();
}

/// An active account bound to its own person, holding tenant-wide `grants`
/// as (domain, levels); returns the account and its employee.
pub async fn person(w: &World, tag: &str, grants: &[(&str, &[&str])]) -> (UserId, Uuid) {
    let user = seed_active_user(&w.pool, *w.org.as_uuid(), "MEMBER", tag).await;
    let (employee, _) = person_fixtures::bind_user_to_distinct_person(&w.pool, user).await;
    for (domain, levels) in grants {
        org_change_fixtures::grant_levels(&w.pool, user, domain, levels).await;
    }
    (user, employee)
}

pub const DRAFTS: &[(&str, &[&str])] = &[("org", &["view", "edit"])];
pub const APPROVES: &[(&str, &[&str])] = &[("org", &["view", "approve"])];

/// The tenant's active org-structure policy: (resolver, role_key, user_id) steps.
pub async fn policy(w: &World, steps: &[(&str, Option<&str>, Option<Uuid>)]) {
    sqlx::query("UPDATE approval_policies SET active = false WHERE org_id = $1")
        .bind(*w.org.as_uuid())
        .execute(&w.pool)
        .await
        .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_policies (org_id, doc_class, version, default_step_business_days, \
         allow_delegation, active, created_by) \
         VALUES ($1, 'org_structure', \
           (SELECT COALESCE(MAX(version), 0) + 1 FROM approval_policies WHERE org_id = $1), \
           2, true, true, $2) RETURNING id",
    )
    .bind(*w.org.as_uuid())
    .bind(*w.admin.as_uuid())
    .fetch_one(&w.pool)
    .await
    .unwrap();
    for (order, (resolver, role_key, user_id)) in (1_i32..).zip(steps) {
        sqlx::query(
            "INSERT INTO approval_policy_steps (org_id, policy_id, step_order, step_kind, \
             resolver_kind, role_key, user_id) VALUES ($1, $2, $3, 'APPROVE', $4, $5, $6)",
        )
        .bind(*w.org.as_uuid())
        .bind(id)
        .bind(order)
        .bind(resolver)
        .bind(role_key)
        .bind(user_id)
        .execute(&w.pool)
        .await
        .unwrap();
    }
}

/// A department placed at a workplace; `unit_head` heads the department and
/// `workplace_head` the workplace, each as PRIMARY from today.
pub async fn unit(w: &World, unit_head: Option<Uuid>, workplace_head: Option<Uuid>) -> Uuid {
    let (org, pool) = (*w.org.as_uuid(), &w.pool);
    let (entity, workplace) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')")
        .bind(org).bind(entity).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$3,true,'MIGRATION')")
        .bind(org).bind(workplace).bind(entity).execute(pool).await.unwrap();
    let unit: Uuid = sqlx::query_scalar("INSERT INTO org_units (org_id) VALUES ($1) RETURNING id")
        .bind(org)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) VALUES ($1,$2,1,$3,$4,$5,$6,'{}')")
        .bind(org).bind(unit).bind(Uuid::new_v4()).bind(*w.admin.as_uuid())
        .bind(vec![0_u8; 32]).bind(json!({ "name": "Eng", "kind": "department", "status": "active" }))
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,valid_from,change_mode,command_id) VALUES ($1,$2,$3,$4,'2026-01-01','MIGRATION',$5)")
        .bind(org).bind(unit).bind(entity).bind(workplace).bind(Uuid::new_v4())
        .execute(pool).await.unwrap();
    for (kind, target, head) in [
        ("ORG_UNIT", unit, unit_head),
        ("WORKPLACE", workplace, workplace_head),
    ] {
        let Some(head) = head else { continue };
        sqlx::query(
            "INSERT INTO org_unit_head_appointments \
             (org_id, target_kind, target_id, employee_id, head_role, valid_from, created_by) \
             VALUES ($1, $2, $3, $4, 'PRIMARY', CURRENT_DATE - 1, $5)",
        )
        .bind(org)
        .bind(kind)
        .bind(target)
        .bind(head)
        .bind(*w.admin.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    }
    unit
}

/// A draft by `drafter` on `unit` (or on a fresh region when `None`).
pub async fn draft(w: &World, drafter: UserId, unit: Option<Uuid>) -> Uuid {
    let (kind, target) = match unit {
        Some(unit) => ("ORG_UNIT", unit),
        None => {
            let region: Uuid = sqlx::query_scalar(
                "INSERT INTO regions (org_id, name) VALUES ($1, $2) RETURNING id",
            )
            .bind(*w.org.as_uuid())
            .bind(format!("Region {}", Uuid::new_v4().simple()))
            .fetch_one(&w.pool)
            .await
            .unwrap();
            ("REGION", region)
        }
    };
    sqlx::query_scalar(
        "INSERT INTO org_change_requests (org_id, code, kind, status, target_kind, target_ref, \
         target_label, effective_date, reason, proposal, drafted_by, idempotency_key, \
         request_fingerprint) VALUES ($1, $2, 'REORG', 'DRAFT', $3, $4, 'Target', \
         CURRENT_DATE + 7, 'Step authority', '[]'::jsonb, $5, $6, repeat('b', 64)) RETURNING id",
    )
    .bind(*w.org.as_uuid())
    .bind(format!(
        "OC-2026-{:04}",
        (Uuid::new_v4().as_u128() % 9000) + 1000
    ))
    .bind(kind)
    .bind(target.to_string())
    .bind(*drafter.as_uuid())
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&w.pool)
    .await
    .unwrap()
}

pub async fn delegate(w: &World, delegator: UserId, delegate: UserId) {
    sqlx::query(
        "INSERT INTO approval_delegations (org_id, delegator_user_id, delegate_user_id, \
         valid_from, valid_to, reason, created_by) \
         VALUES ($1, $2, $3, CURRENT_DATE - 1, CURRENT_DATE + 5, 'Leave cover', $2)",
    )
    .bind(*w.org.as_uuid())
    .bind(*delegator.as_uuid())
    .bind(*delegate.as_uuid())
    .execute(&w.pool)
    .await
    .unwrap();
}

pub fn code(result: Result<impl std::fmt::Debug, PgOrgChangeError>) -> Option<&'static str> {
    match result {
        Err(PgOrgChangeError::Domain(e) | PgOrgChangeError::Frozen(e)) => e.code,
        other => panic!("expected a coded refusal, got {other:?}"),
    }
}

/// Everything a refused decision must leave unchanged.
pub async fn snapshot(pool: &PgPool, id: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_array( \
           (SELECT to_jsonb(r) FROM org_change_requests r WHERE r.id = $1), \
           (SELECT jsonb_agg(to_jsonb(s) ORDER BY s.round, s.step_order) \
              FROM org_change_approval_steps s WHERE s.request_id = $1), \
           (SELECT count(*) FROM org_change_events e WHERE e.request_id = $1), \
           (SELECT count(*) FROM gov_approvals g WHERE g.kind = 'org_change_step'))",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}
