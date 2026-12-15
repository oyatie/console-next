// SPDX-License-Identifier: LicenseRef-Proprietary
//! What keeps a setup import's organisation to its own: one company spelled two ways is one
//! legal entity, creating takes the organisation screens' grants, and nothing is created
//! once the tenant is live. People and companies are synthetic.

use console_kernel_core::BranchScope;
use console_platform_authz::access::model::{NodeKind, ScopeGrant};
use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel};
use sqlx::PgPool;

use crate::harness::importer;
use crate::setup_org::{ENTITIES, PLACED, count, dry, placed, roster};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_nothing_is_created_unasked(pool: PgPool) {
    let i = importer(pool).await;
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(i.org())
        .execute(&i.owner)
        .await
        .unwrap();
    let (_, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    assert_eq!(plan.setup_creates, None);
    assert!(placed(&plan).iter().all(|(w, _)| w.is_none()));
}

/// The second person's legal entity, written in full-width letters.
fn two_spellings() -> Vec<Vec<String>> {
    let mut rows = roster(1)[..3].to_vec();
    rows[2][4] = "\u{ff33}ynthetic One Co.".into();
    rows
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn spellings_of_one_registered_name_create_one_legal_entity(pool: PgPool) {
    let i = importer(pool).await;
    let (_, plan) = dry(&i, "two-spellings.xlsx", &two_spellings()).await;
    let creates = plan
        .setup_creates
        .expect("the dry run counts what it creates");
    assert_eq!((creates.legal_entities, creates.workplaces), (1, 1));
    let at = placed(&plan);
    assert_eq!(at[0], at[1]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn creating_the_organisation_takes_the_grants_to_write_it(pool: PgPool) {
    use console_hr_adapter_postgres::import::types::EmployeeImportApplyRequest;
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    let mut member = i.f.principal.clone();
    member.roles = [console_platform_authz::Role::Member].into();
    let body = || EmployeeImportApplyRequest {
        dry_run_digest: plan.dry_run_digest.clone(),
        skip_unresolved: false,
    };
    let apply = (i.f.hr).apply_import(member.clone(), i.store.clone(), run, body());
    let refused = crate::harness::with_driver_slot(apply).await.unwrap_err();
    assert_eq!(refused.status.as_u16(), 403, "{refused:?}");
    assert_eq!((count(&i, ENTITIES).await, count(&i, PLACED).await), (0, 0));

    // A legal entity manage grant over one legal entity creates no new one.
    let one = member
        .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
            Feature::LegalEntityManage,
            PermissionLevel::Allow,
            BranchScope::All,
        )])
        .with_scope_grants(vec![ScopeGrant {
            feature: Feature::LegalEntityManage,
            kind: NodeKind::LegalEntity,
            id: uuid::Uuid::new_v4(),
        }]);
    let apply = (i.f.hr).apply_import(one, i.store.clone(), run, body());
    let refused = crate::harness::with_driver_slot(apply).await.unwrap_err();
    assert_eq!(refused.status.as_u16(), 403, "{refused:?}");
    assert_eq!((count(&i, ENTITIES).await, count(&i, PLACED).await), (0, 0));

    // The founder, as onboarding makes them (a super administrator and nothing more), creates it.
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(count(&i, ENTITIES).await, 2);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_dry_run_made_during_setup_creates_nothing_once_the_tenant_is_live(pool: PgPool) {
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    assert!(plan.setup_creates.is_some());
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(i.org())
        .execute(&i.owner)
        .await
        .unwrap();
    assert!(i.apply(run, &plan.dry_run_digest).await.is_err());
    assert_eq!((count(&i, ENTITIES).await, count(&i, PLACED).await), (0, 0));
}
