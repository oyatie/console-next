// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may create a setup import's organisation: the tenant's founder (a super administrator,
//! as onboarding makes them) and a legal entity manage grant over the whole tenant; a grant on
//! one legal entity creates no new one.

use console_hr_domain::import::setup_org::{NewEntity, SetupOrg};
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::access::model::{NodeKind, ScopeGrant};
use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel, Principal, Role};
use uuid::Uuid;

use super::may_create;

fn one_new_entity() -> SetupOrg {
    SetupOrg {
        legal_entities: vec![NewEntity {
            id: Uuid::new_v4(),
            name: "Synthetic One Co.".into(),
            opened: None,
        }],
        ..SetupOrg::default()
    }
}

fn person(role: Role) -> Principal {
    Principal::new(
        UserId::new(),
        OrgId::one(),
        [role].into_iter().collect(),
        BranchScope::All,
    )
}

/// A member whose legal entity manage grant reaches `node`.
fn granted(kind: NodeKind, id: Uuid) -> Principal {
    person(Role::Member)
        .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
            Feature::LegalEntityManage,
            PermissionLevel::Allow,
            BranchScope::All,
        )])
        .with_scope_grants(vec![ScopeGrant {
            feature: Feature::LegalEntityManage,
            kind,
            id,
        }])
}

#[test]
fn the_founder_creates_the_organisation_a_setup_roster_names() {
    assert!(may_create(&person(Role::SuperAdmin), &one_new_entity()).is_ok());
}

#[test]
fn a_manage_grant_over_the_tenant_creates_and_one_over_a_single_legal_entity_does_not() {
    let tenant = granted(NodeKind::Tenant, Uuid::nil());
    assert!(may_create(&tenant, &one_new_entity()).is_ok());
    let one = granted(NodeKind::LegalEntity, Uuid::new_v4());
    let refused = may_create(&one, &one_new_entity()).unwrap_err();
    assert_eq!(refused.status.as_u16(), 403);
    assert!(may_create(&person(Role::Member), &one_new_entity()).is_err());
}
