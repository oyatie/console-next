// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use crate::access::NodeKind;
use crate::{
    DatedFeatureGrant, EffectiveFeatureGrant, GrantValidity, PermissionLevel, Role,
    SupportPrincipal, authorize, authorize_capability, authorize_org_wide,
};
use console_kernel_core::{AccessScope, BranchScope, OrgId, ScopeNodeId, UserId};
use std::collections::BTreeSet;

fn principal(role: Role, membership: BranchScope) -> Principal {
    Principal::new(
        UserId::new(),
        OrgId::new(),
        BTreeSet::from([role]),
        membership,
    )
}

fn parity(p: &Principal, action: Action, ids: &[BranchId]) {
    assert_eq!(
        permit_organization(p, action).is_ok(),
        authorize_org_wide(p, action).is_ok(),
        "organization {action:?} {p:?}"
    );
    assert_eq!(
        permit_capability(p, action).is_ok(),
        authorize_capability(p, action).is_ok(),
        "capability {action:?} {p:?}"
    );
    let audience = feature_branches(p, &[action.feature()]);
    for &branch in ids {
        let point = authorize(p, action, branch).is_ok();
        assert_eq!(
            permit_branch(p, action, branch).is_ok(),
            point,
            "branch {action:?} {branch:?}"
        );
        if p.support.is_none() && action.required_permission() == PermissionLevel::Allow {
            assert_eq!(
                audience.as_ref().is_ok_and(|s| s.allows(branch)),
                point,
                "visible {action:?} {branch:?}"
            );
        }
    }
}

#[test]
fn role_catalog_preserves_permission_levels_resource_and_organization_scope() {
    let branch = BranchId::new();
    let outside = BranchId::new();
    for role in Role::ALL {
        for scope in [
            BranchScope::none(),
            BranchScope::single(branch),
            BranchScope::All,
        ] {
            let p = principal(role, scope);
            for f in Feature::ALL {
                for action in [Action::from(f), Action::limited(f), Action::request(f)] {
                    parity(&p, action, &[branch, outside]);
                }
            }
        }
    }
}

#[test]
fn role_and_custom_grants_cannot_escape_the_token_ceiling_or_spill_into_other_features() {
    let (first, second, outside) = (BranchId::new(), BranchId::new(), BranchId::new());
    let run = Feature::EquipmentRegisterRead;
    let edit = Feature::EquipmentRegisterEdit;
    let mut p = principal(Role::Member, BranchScope::All);
    p.effective_feature_grants = vec![
        EffectiveFeatureGrant::new(run, PermissionLevel::Allow, BranchScope::single(first)),
        EffectiveFeatureGrant::new(edit, PermissionLevel::Allow, BranchScope::single(second)),
        EffectiveFeatureGrant::new(run, PermissionLevel::Limited, BranchScope::single(outside)),
    ];
    for action in [Action::from(run), Action::limited(run), Action::from(edit)] {
        parity(&p, action, &[first, second, outside]);
    }
    let both = feature_branches(&p, &[run, edit]).unwrap();
    assert_eq!(both.branch_ids().unwrap().len(), 2);
    assert!(!both.allows(outside));
    p.effective_feature_grants.push(EffectiveFeatureGrant::new(
        run,
        PermissionLevel::Allow,
        BranchScope::single(second),
    ));
    p.branch_scope = BranchScope::Branches(BTreeSet::from([first, second]));
    assert!(
        permit_capability(&p, run).is_err(),
        "two partial grants cannot authorize a branchless action"
    );
    assert_eq!(
        feature_branches(&p, &[run]).unwrap().as_scope(),
        &p.branch_scope
    );
    p.effective_feature_grants.push(EffectiveFeatureGrant::new(
        edit,
        PermissionLevel::Allow,
        BranchScope::All,
    ));
    p.access_scope = AccessScope::new(
        console_kernel_core::AccessScopeLevel::Branch,
        ScopeNodeId::from_uuid(*first.as_uuid()),
    );
    p.branch_scope =
        crate::effective_branch_scope_for_tenant(BranchScope::All, p.access_scope, p.org_id)
            .unwrap();
    for feature in [run, edit] {
        parity(&p, feature.into(), &[first, second, outside]);
        assert_eq!(
            feature_branches(&p, &[feature]).unwrap(),
            BranchAudience::single(first)
        );
        assert!(permit_organization(&p, feature).is_err());
    }
    p.effective_feature_grants.clear();
    p.dated_feature_grants.push(DatedFeatureGrant::new(
        EffectiveFeatureGrant::new(run, PermissionLevel::Allow, BranchScope::All),
        GrantValidity::always(),
    ));
    parity(&p, run.into(), &[first, second, outside]);
    assert!(feature_branches(&p, &[run]).is_err());
    assert_eq!(BranchAudience::none().branch_ids(), Some(vec![]));
    assert_eq!(BranchAudience::all().branch_ids(), None);
}

#[test]
fn support_uses_its_own_cedar_policy_and_never_inherits_an_operational_role() {
    let branch = BranchId::new();
    let mut p = principal(Role::SuperAdmin, BranchScope::none());
    p.support = Some(SupportPrincipal {
        active: true,
        org_id: *p.org_id.as_uuid(),
        operator_approved: true,
        tenant_approved: true,
        session_id: uuid::Uuid::new_v4(),
        operator_label: "test".into(),
        scope: vec!["order_read".into()],
        reveal_classes: vec![],
    });
    parity(&p, Feature::WorkOrderReadAll.into(), &[branch]);
    parity(&p, Feature::AssigneeManage.into(), &[branch]);
    assert!(
        feature_branches(&p, &[Feature::WorkOrderReadAll])
            .unwrap()
            .is_empty()
    );
    assert!(feature_branches(&p, &[Feature::AssigneeManage]).is_err());
}

#[test]
fn governed_consulting_grants_keep_their_tenant_and_action_boundary() {
    let mut p = principal(Role::Member, BranchScope::none());
    let grant = crate::access::ScopeGrant {
        feature: Feature::ConsultingManage,
        kind: NodeKind::Tenant,
        id: *p.org_id.as_uuid(),
    };
    p.scope_grants.push(grant);
    assert!(permit_consulting(&p, Feature::ConsultingManage).is_ok());
    assert!(permit_consulting(&p, Feature::ConsultingRead).is_err());
    assert!(permit_consulting(&p, Feature::NoticeManage).is_err());
    p.scope_grants[0].kind = NodeKind::Workplace;
    assert!(permit_consulting(&p, Feature::ConsultingManage).is_err());
    p.scope_grants[0].kind = NodeKind::Tenant;
    p.support = Some(SupportPrincipal {
        active: true,
        org_id: *p.org_id.as_uuid(),
        operator_approved: true,
        tenant_approved: true,
        session_id: uuid::Uuid::new_v4(),
        operator_label: "test".into(),
        scope: vec!["consulting_actions".into()],
        reveal_classes: vec![],
    });
    assert!(permit_consulting(&p, Feature::ConsultingManage).is_err());
    p.support = None;
    p.scope_grants[0].id = uuid::Uuid::new_v4();
    assert!(permit_consulting(&p, Feature::ConsultingManage).is_err());
}
