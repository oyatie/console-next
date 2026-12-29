//! Direct department writes require `org_change_apply` where the department lies. Cedar decides
//! whether the holder may change departments at all; [`reach`] says where, and the write refuses a
//! department outside it in its own transaction, by the place the department has then.
//! Approval mode `route` refuses before Cedar authorization; no legacy decision is allowed.

use uuid::Uuid;

use super::super::action_schema::ActionSchema;
use super::super::facts::Facts;
use super::super::facts::scope::granted_scope;
use super::super::facts::second_person::ACTOR_HOLDS_PERMISSION;
use crate::{Feature, PermissionLevel, Principal};

pub const SCHEMA: ActionSchema = ActionSchema {
    denial_codes: &[],
    feature: Feature::OrgUnitManage,
    version: "2026-10-crud-org-unit-manage-v1",
    facts: &[ACTOR_HOLDS_PERMISSION],
    policies: r#"permit(principal, action == Action::"org_unit_manage", resource)
when {
  principal.org == resource.org &&
  context.actor_holds_permission
};
"#,
};

/// Where `principal` may change departments: `None` is the whole company, otherwise the legal
/// entities and workplaces its own `org_change_apply` grants name. What else it may read never moves
/// this, in either direction. A support session never changes one.
#[must_use]
pub fn reach(principal: &Principal) -> Option<Vec<Uuid>> {
    let feature = Feature::OrgChangeApply;
    if principal.support.is_some() || !crate::decide::has_branch_scope(principal) {
        return Some(Vec::new());
    }
    let by_role = (principal.roles.iter()).any(|role| {
        crate::decide::permission_for(*role, feature).satisfies(PermissionLevel::Allow)
    });
    if by_role {
        return None;
    }
    granted_scope(principal.scopes_for(feature).map(|g| (g.kind, g.id)))
}

/// The fact of a door over the whole company (a setup import, a setup removal).
#[must_use]
pub fn decision_facts(principal: &Principal) -> Facts {
    Facts::new().bool(ACTOR_HOLDS_PERMISSION.name, reach(principal).is_none())
}

/// The fact of a door that then asks where the department lies: held somewhere in the company.
#[must_use]
pub fn decision_facts_at_a_place(principal: &Principal) -> Facts {
    let somewhere = reach(principal).is_none_or(|places| !places.is_empty());
    Facts::new().bool(ACTOR_HOLDS_PERMISSION.name, somewhere)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use console_kernel_core::{BranchScope, OrgId, UserId};

    use crate::cedar_pbac::action_schema::compile_action_bundle;
    use crate::cedar_pbac::facts::{Facts, evaluate_with_facts};
    use crate::{
        Action, AuthorizationRequest, AuthorizationResource, CedarEvaluation, Feature, Principal,
    };

    fn decide(principal_org: OrgId, resource_org: OrgId, facts: &Facts) -> bool {
        let principal = Principal::new(
            UserId::new(),
            principal_org,
            Default::default(),
            BranchScope::All,
        );
        let bundle = compile_action_bundle(principal_org, 1, Feature::OrgUnitManage).unwrap();
        let request = AuthorizationRequest::new(
            principal,
            Action::new(Feature::OrgUnitManage),
            AuthorizationResource::org_wide(resource_org, "org_unit"),
        );
        matches!(
            evaluate_with_facts(&request, &bundle, facts),
            CedarEvaluation::Allow { .. }
        )
    }

    #[test]
    fn only_a_holder_of_its_own_tenant_changes_its_units() {
        let org = OrgId::new();
        let holds = Facts::new().bool("actor_holds_permission", true);
        assert!(decide(org, org, &holds));
        assert!(!decide(
            org,
            org,
            &Facts::new().bool("actor_holds_permission", false)
        ));
        // Another tenant's unit, or a request without the fact, denies.
        assert!(!decide(org, OrgId::new(), &holds));
        assert!(!decide(org, org, &Facts::new()));
        assert!(!decide(
            org,
            org,
            &Facts::new().string("actor_holds_permission", "true")
        ));
    }

    #[test]
    fn a_grant_at_one_workplace_reaches_that_workplace_whatever_else_is_read() {
        use crate::access::model::{NodeKind, ScopeGrant};
        use crate::{EffectiveFeatureGrant, PermissionLevel};
        use console_kernel_core::BranchId;
        let (workplace, elsewhere) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        let here = BranchScope::single(BranchId::new());
        let grant = |feature, kind, id| ScopeGrant { feature, kind, id };
        for reading in [here.clone(), BranchScope::All] {
            let person = Principal::new(
                UserId::new(),
                OrgId::new(),
                Default::default(),
                reading.clone(),
            )
            .with_effective_feature_grants(vec![
                EffectiveFeatureGrant::new(
                    Feature::OrgChangeApply,
                    PermissionLevel::Allow,
                    here.clone(),
                ),
                EffectiveFeatureGrant::new(Feature::OrgChangeRead, PermissionLevel::Allow, reading),
            ])
            .with_scope_grants(vec![
                grant(Feature::OrgChangeApply, NodeKind::Workplace, workplace),
                grant(Feature::OrgChangeRead, NodeKind::Workplace, elsewhere),
            ]);
            assert_eq!(super::reach(&person), Some(vec![workplace]));
            let holds = |facts| facts == Facts::new().bool("actor_holds_permission", true);
            assert!(holds(super::decision_facts_at_a_place(&person)));
            assert!(!holds(super::decision_facts(&person)));
        }
    }

    #[test]
    fn the_whole_company_follows_the_role_or_a_grant_over_the_company() {
        use crate::access::model::{NodeKind, ScopeGrant};
        use crate::{EffectiveFeatureGrant, PermissionLevel, Role};
        let person = |role: Role| {
            Principal::new(
                UserId::new(),
                OrgId::new(),
                [role].into_iter().collect(),
                BranchScope::All,
            )
        };
        let holds = |p: &Principal| {
            super::decision_facts(p) == Facts::new().bool("actor_holds_permission", true)
        };
        assert!(holds(&person(Role::SuperAdmin)));
        assert!(!holds(&person(Role::Member)));
        let granted =
            person(Role::Member).with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
                Feature::OrgChangeApply,
                PermissionLevel::Allow,
                BranchScope::All,
            )]);
        // Reading the whole company beside a grant of no place does not say where it counts.
        assert!(!holds(&granted));
        let over_the_company = granted.with_scope_grants(vec![ScopeGrant {
            feature: Feature::OrgChangeApply,
            kind: NodeKind::Tenant,
            id: uuid::Uuid::nil(),
        }]);
        assert!(holds(&over_the_company));
    }
}
