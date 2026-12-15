// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may run a write over every person in the tenant.
use std::collections::BTreeSet;

use console_kernel_core::{BranchId, BranchScope, OrgId, UserId};
use console_platform_authz::access::{NodeKind, ScopeGrant};
use console_platform_authz::{Feature, Principal, Role};
use uuid::Uuid;

use super::tenant_wide;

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
