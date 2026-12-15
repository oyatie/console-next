// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use console_kernel_core::{BranchScope, OrgId, Timestamp, UserId};
use console_platform_authz::access::{Domain, Level, NodeKind, load_access_subject};
use console_platform_authz::cedar_pbac::enforce::enforce_action;
use console_platform_authz::cedar_pbac::facts::Facts;
use console_platform_authz::cedar_pbac::facts::scope::scope_facts;
use console_platform_authz::{AuthorizationResource, Feature, Principal, Role, SubjectFreshness};
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use sqlx::PgPool;
use uuid::Uuid;

fn settings_facts(
    holds: bool,
    granted_entities: Option<&[Uuid]>,
    direction: &str,
    step_up: bool,
) -> Facts {
    let base = Facts::new()
        .bool("actor_holds_permission", holds)
        .string("direction", direction)
        .bool("step_up", step_up)
        .bool("setup", false);
    scope_facts(base, granted_entities, &[])
}

fn principal_for(org: OrgId, user: UserId, policy_version: u64, ops: bool) -> Principal {
    Principal::new(user, org, BTreeSet::from([Role::Member]), BranchScope::All)
        .with_tenant_ops(ops)
        .with_authz_freshness(SubjectFreshness {
            policy_version,
            ..SubjectFreshness::default()
        })
}

#[test]
fn enforce_action_reflects_grant_scope_and_org_changes_immediately_with_warm_cache() {
    let org_a = OrgId::from_uuid(Uuid::new_v4());
    let org_b = OrgId::from_uuid(Uuid::new_v4());
    let user = UserId::new();
    let res_a = AuthorizationResource::org_wide(org_a, "setting");
    let res_b = AuthorizationResource::org_wide(org_b, "setting");

    // Warm OnceLock action schema cache with an allowed tenant-wide grant.
    let p_a_v1 = principal_for(org_a, user, 1, false);
    assert!(
        enforce_action(
            &p_a_v1,
            Feature::SettingsManage,
            res_a.clone(),
            &settings_facts(true, None, "tighten", false),
        )
        .is_ok()
    );

    // Revoking permission takes effect immediately on the very next call.
    let p_a_v2 = principal_for(org_a, user, 2, false);
    assert!(
        enforce_action(
            &p_a_v2,
            Feature::SettingsManage,
            res_a.clone(),
            &settings_facts(false, Some(&[]), "tighten", false),
        )
        .is_err()
    );

    // Narrowing grant to legal-entity scope immediately yields scope_tenant_wide_only.
    let le_id = Uuid::new_v4();
    let err = enforce_action(
        &p_a_v2,
        Feature::SettingsManage,
        res_a.clone(),
        &settings_facts(true, Some(&[le_id]), "tighten", false),
    )
    .unwrap_err();
    assert_eq!(err.code, Some("scope_tenant_wide_only"));

    // Cross-tenant evaluation using the same cached schema denies immediately.
    let p_b_v1 = principal_for(org_b, user, 1, true);
    assert!(
        enforce_action(
            &p_b_v1,
            Feature::SettingsManage,
            res_a.clone(),
            &settings_facts(true, None, "tighten", false),
        )
        .is_err()
    );
    // Same org_b principal against org_b resource allows immediately.
    assert!(
        enforce_action(
            &p_b_v1,
            Feature::SettingsManage,
            res_b,
            &settings_facts(true, None, "tighten", false),
        )
        .is_ok()
    );

    // Re-granting tenant-wide permission on org_a immediately allows again.
    let p_a_v3 = principal_for(org_a, user, 3, false);
    assert!(
        enforce_action(
            &p_a_v3,
            Feature::SettingsManage,
            res_a,
            &settings_facts(true, None, "tighten", false),
        )
        .is_ok()
    );
}

async fn decide_from_db(
    rt: &PgPool,
    org: OrgId,
    actor: UserId,
    policy_version: u64,
) -> Result<(), console_kernel_core::KernelError> {
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let subject = load_access_subject(&mut tx, org, *actor.as_uuid(), Timestamp::now_utc())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (mut holds, mut tenant_wide, mut entities) = (false, false, Vec::new());
    for grant in &subject.grants {
        let covers = grant
            .lines
            .iter()
            .any(|l| l.domain == Domain::Settings && l.levels.contains(&Level::Edit));
        if !covers {
            continue;
        }
        holds = true;
        if let Some(leaf) = grant.scope.0.first() {
            if leaf.kind == NodeKind::Tenant {
                tenant_wide = true;
            } else {
                entities.push(leaf.id);
            }
        }
    }
    let principal = principal_for(org, actor, policy_version, subject.is_ops);
    let scope_slice = (!tenant_wide).then_some(entities.as_slice());
    enforce_action(
        &principal,
        Feature::SettingsManage,
        AuthorizationResource::org_wide(org, "setting"),
        &settings_facts(holds, scope_slice, "tighten", false),
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn mutating_access_grants_changes_enforce_action_verdict_immediately(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let maker = seed_org_and_super_admin(&pool, *org.as_uuid(), "cache-inv").await;
    let actor = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "settings-holder").await;
    let le = Uuid::new_v4();
    sqlx::query("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')")
        .bind(org.as_uuid()).bind(le).execute(&pool).await.unwrap();

    let role = Uuid::new_v4();
    sqlx::query("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,'Settings Admin','ACTIVE',1,$3)")
        .bind(org.as_uuid()).bind(role).bind(maker.as_uuid()).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,'Settings Admin','ACTIVE','SETUP',$3)")
        .bind(org.as_uuid()).bind(role).bind(maker.as_uuid()).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,'settings',ARRAY['view','edit'])")
        .bind(org.as_uuid()).bind(role).execute(&pool).await.unwrap();

    let grant: Uuid = sqlx::query_scalar(
        "INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,valid_from,effective_in_setup,change_mode,reason_code,granted_by) \
         VALUES ($1,$2,$3,'TENANT',now()-interval '1 day',true,'SETUP','TEST',$4) RETURNING id",
    )
    .bind(org.as_uuid()).bind(actor.as_uuid()).bind(role).bind(maker.as_uuid())
    .fetch_one(&pool).await.unwrap();

    let rt = runtime_role_pool(&pool).await;

    // 1. Tenant-wide grant allows and warms the static Cedar action schema cache.
    assert!(decide_from_db(&rt, org, actor, 1).await.is_ok());

    // 2. Revoking the grant in Postgres denies immediately on the very next call.
    sqlx::query("UPDATE access_grants SET status='REVOKED', revoked_at=now(), revoked_by=$3 WHERE org_id=$1 AND id=$2")
        .bind(org.as_uuid()).bind(grant).bind(maker.as_uuid()).execute(&pool).await.unwrap();
    assert!(decide_from_db(&rt, org, actor, 2).await.is_err());

    // 3. Granting legal-entity-only scope immediately enforces scope_tenant_wide_only.
    sqlx::query(
        "INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,legal_entity_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) \
         VALUES ($1,$2,$3,'LEGAL_ENTITY',$4,now()-interval '1 day',true,'SETUP','TEST',$5)",
    )
    .bind(org.as_uuid()).bind(actor.as_uuid()).bind(role).bind(le).bind(maker.as_uuid())
    .execute(&pool).await.unwrap();
    let err = decide_from_db(&rt, org, actor, 3).await.unwrap_err();
    assert_eq!(err.code, Some("scope_tenant_wide_only"));

    // 4. Re-granting tenant-wide scope immediately restores Allow.
    sqlx::query(
        "INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,valid_from,effective_in_setup,change_mode,reason_code,granted_by) \
         VALUES ($1,$2,$3,'TENANT',now()-interval '1 day',true,'SETUP','TEST',$4)",
    )
    .bind(org.as_uuid()).bind(actor.as_uuid()).bind(role).bind(maker.as_uuid())
    .execute(&pool).await.unwrap();
    assert!(decide_from_db(&rt, org, actor, 4).await.is_ok());
}
