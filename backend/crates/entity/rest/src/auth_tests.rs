// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may run a write over every person in the tenant.
use std::collections::BTreeSet;

use console_kernel_core::{BranchId, BranchScope, OrgId, UserId};
use console_platform_authz::access::{NodeKind, ScopeGrant};
use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel, Principal, Role};
use uuid::Uuid;

use super::{Need, actor_of, tenant_wide, whole_tenant};

const PEOPLE: Feature = Feature::EmployeeDirectoryManage;

fn holder(role: Role, branches: BranchScope, scope: Option<(NodeKind, Uuid)>) -> Principal {
    let principal = Principal::new(
        UserId::new(),
        OrgId::one(),
        [role].into_iter().collect(),
        branches,
    );
    principal.with_scope_grants(
        scope
            .into_iter()
            .map(|(kind, id)| ScopeGrant {
                feature: PEOPLE,
                kind,
                id,
            })
            .collect(),
    )
}

#[test]
fn a_grant_naming_the_tenant_reaches_everyone() {
    let tenant = Some((NodeKind::Tenant, Uuid::nil()));
    assert!(tenant_wide(
        &holder(Role::Member, BranchScope::All, tenant),
        PEOPLE
    ));
    assert!(tenant_wide(
        &holder(Role::SuperAdmin, BranchScope::All, None),
        PEOPLE
    ));
}

#[test]
fn a_grant_on_one_legal_entity_does_not() {
    let entity = Some((NodeKind::LegalEntity, Uuid::new_v4()));
    assert!(!tenant_wide(
        &holder(Role::Member, BranchScope::All, entity),
        PEOPLE
    ));
}

#[test]
fn a_legacy_holder_limited_to_some_branches_does_not() {
    let some = BranchScope::Branches(BTreeSet::from([BranchId::new()]));
    assert!(!tenant_wide(&holder(Role::Executive, some, None), PEOPLE));
}

fn roles(roles: &[Role]) -> Principal {
    Principal::new(
        UserId::new(),
        OrgId::one(),
        roles.iter().copied().collect(),
        BranchScope::All,
    )
}

#[test]
fn an_org_wide_role_lends_no_reach_to_a_door_it_does_not_allow() {
    // EXECUTIVE spans the tenant but does not manage people; ADMIN manages people but is not org-wide.
    let both = roles(&[Role::Admin, Role::Executive]);
    assert!(!tenant_wide(&both, PEOPLE));
    assert!(tenant_wide(&both, Feature::OrgChangeApply));
    assert!(!tenant_wide(&roles(&[Role::Admin]), PEOPLE));
    assert!(tenant_wide(&roles(&[Role::SuperAdmin]), PEOPLE));
}

#[test]
fn a_tenant_wide_door_needs_its_own_tenant_reach() {
    let refused = |p: &Principal, need: Need| whole_tenant(actor_of(p), p, need).is_err();
    // A tenant grant in another domain widens what a built-in ADMIN reads, not the people doors.
    let admin = roles(&[Role::Admin]).with_scope_grants(vec![ScopeGrant {
        feature: Feature::AttendanceOvertimeDecide,
        kind: NodeKind::Tenant,
        id: Uuid::nil(),
    }]);
    assert!(refused(&admin, Need::People));
    let both = roles(&[Role::Admin, Role::Executive]);
    assert!(refused(&both, Need::People));
    assert!(!refused(&both, Need::Structure));
    let tenant = Some((NodeKind::Tenant, Uuid::nil()));
    assert!(!refused(
        &holder(Role::Member, BranchScope::All, tenant),
        Need::People
    ));
}

#[test]
fn an_org_wide_custom_grant_holds_its_door_and_a_narrow_one_does_not() {
    let custom = |scope| {
        roles(&[Role::Member]).with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
            PEOPLE,
            PermissionLevel::Allow,
            scope,
        )])
    };
    assert!(tenant_wide(&custom(BranchScope::All), PEOPLE));
    assert!(!tenant_wide(
        &custom(BranchScope::single(BranchId::new())),
        PEOPLE
    ));
    assert!(!tenant_wide(
        &custom(BranchScope::All),
        Feature::OrgChangeApply
    ));
}
