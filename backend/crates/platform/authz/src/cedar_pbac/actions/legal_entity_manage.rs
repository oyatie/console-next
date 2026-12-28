//! `legal_entity_manage` (decisions #14.2): register and revise legal entity ·
//! business registration · workplace, and void them during setup. Its own permission,
//! apart from the org-change grants, so department restructuring and data at the level
//! of the business registration certificate
//! can be granted independently. Holders: SUPER_ADMIN and EXECUTIVE (the
//! holders of `org_change_apply`, which these writes used before) and anyone whose
//! grant carries it (the org edit line; permissions are configurable, not fixed to a
//! role), within their scope grants (decisions #15: the same rule for any legal entity,
//! the holder's employer or not). Backstop: the tenant-phase admission and the entity
//! tables' triggers. Enforced and fail-closed from the start.

use uuid::Uuid;

use super::super::action_schema::{ActionSchema, FactType, RequiredFact};
use super::super::facts::Facts;
use super::super::facts::scope::{
    RESOURCE_ENTITIES, SCOPE_ENTITIES, SCOPE_TENANT, granted_scope, scope_facts,
};
use crate::{Feature, PermissionLevel, Principal, Role};

const HAS_FEATURE_GRANT: RequiredFact = RequiredFact {
    name: "has_feature_grant",
    ty: FactType::Bool,
};

pub const SCHEMA: ActionSchema = ActionSchema {
    denial_codes: &[],
    feature: Feature::LegalEntityManage,
    version: "2026-12-legal-entity-manage-grant-v2",
    facts: &[
        SCOPE_TENANT,
        SCOPE_ENTITIES,
        RESOURCE_ENTITIES,
        HAS_FEATURE_GRANT,
    ],
    policies: r#"permit(principal, action == Action::"legal_entity_manage", resource)
when {
  principal.org == resource.org &&
  (principal.roles.contains("SUPER_ADMIN") || principal.roles.contains("EXECUTIVE") ||
   context.has_feature_grant) &&
  (context.scope_tenant || context.scope_entities.containsAny(context.resource_entities))
};
"#,
};

/// The facts of one decision: the record's own ids, whether a grant carries the permission, and the
/// reach it is decided within. Tenant ops reach the whole tenant;
/// the legacy role holders keep their reader's `reach` (`None` = the whole tenant); anyone else
/// reaches only the nodes their own manage grants name, so a reading grant in another domain never
/// widens it, and a grant naming no legal entity or workplace manages nothing.
#[must_use]
pub fn decision_facts(principal: &Principal, reach: Option<&[Uuid]>, resource: &[Uuid]) -> Facts {
    let feature = Feature::LegalEntityManage;
    // A grant counts wherever it was given: the reach below keeps it there, so reading more of the
    // company never takes it away.
    let held = principal.effective_feature_grants.iter().any(|grant| {
        grant.feature == feature && grant.permission.satisfies(PermissionLevel::Allow)
    });
    let legacy =
        principal.roles.contains(&Role::SuperAdmin) || principal.roles.contains(&Role::Executive);
    let own = (!principal.is_tenant_ops && !legacy)
        .then(|| granted_scope(principal.scopes_for(feature).map(|g| (g.kind, g.id))));
    let granted = match &own {
        Some(own) => own.as_deref(),
        None if principal.is_tenant_ops => None,
        None => reach,
    };
    scope_facts(Facts::new(), granted, resource).bool(HAS_FEATURE_GRANT.name, held)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use console_kernel_core::{BranchScope, OrgId, UserId};
    use uuid::Uuid;

    use super::decision_facts;
    use crate::access::model::{NodeKind, ScopeGrant};
    use crate::cedar_pbac::action_schema::compile_action_bundle;
    use crate::cedar_pbac::facts::evaluate_with_facts;
    use crate::{
        Action, AuthorizationRequest, AuthorizationResource, CedarEvaluation,
        EffectiveFeatureGrant, Feature, PermissionLevel, Principal, Role,
    };

    fn decide(roles: Vec<Role>, granted: Option<&[Uuid]>, resource: &[Uuid]) -> bool {
        let principal = Principal::new(
            UserId::new(),
            OrgId::one(),
            roles.into_iter().collect(),
            BranchScope::All,
        );
        decide_for(principal, granted, resource)
    }

    fn decide_for(principal: Principal, granted: Option<&[Uuid]>, resource: &[Uuid]) -> bool {
        let org = principal.org_id;
        let bundle = compile_action_bundle(org, 1, Feature::LegalEntityManage).unwrap();
        let facts = decision_facts(&principal, granted, resource);
        let request = AuthorizationRequest::new(
            principal,
            Action::new(Feature::LegalEntityManage),
            AuthorizationResource::org_wide(org, "legal_entity"),
        );
        matches!(
            evaluate_with_facts(&request, &bundle, &facts),
            CedarEvaluation::Allow { .. }
        )
    }

    #[test]
    fn the_org_change_holders_manage_entities_and_nobody_else() {
        let a = Uuid::new_v4();
        assert!(decide(vec![Role::SuperAdmin], None, &[a]));
        assert!(decide(vec![Role::Executive], None, &[]));
        for role in [
            Role::Admin,
            Role::Member,
            Role::Mechanic,
            Role::Receptionist,
        ] {
            assert!(!decide(vec![role], None, &[a]), "{role:?}");
        }
    }

    /// A member holding the org edit line over `scope` (the grant's own nodes).
    fn member(grants: Vec<EffectiveFeatureGrant>, scope: &[(NodeKind, Uuid)]) -> Principal {
        Principal::new(
            UserId::new(),
            OrgId::one(),
            [Role::Member].into_iter().collect(),
            BranchScope::All,
        )
        .with_effective_feature_grants(grants)
        .with_scope_grants(
            scope
                .iter()
                .map(|&(kind, id)| ScopeGrant {
                    feature: Feature::LegalEntityManage,
                    kind,
                    id,
                })
                .collect(),
        )
    }

    fn manage() -> Vec<EffectiveFeatureGrant> {
        vec![EffectiveFeatureGrant::new(
            Feature::LegalEntityManage,
            PermissionLevel::Allow,
            BranchScope::All,
        )]
    }

    #[test]
    fn an_org_edit_grant_manages_entities_without_a_legacy_role() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let tenant = [(NodeKind::Tenant, Uuid::nil())];
        // Configurable permissions: the grant, not a fixed role, carries the permission ...
        assert!(decide_for(member(manage(), &tenant), None, &[a]));
        assert!(decide_for(
            member(manage(), &[(NodeKind::LegalEntity, a)]),
            Some(&[a]),
            &[a]
        ));
        // ... within the grant's reach, and nobody without it.
        assert!(!decide_for(
            member(manage(), &[(NodeKind::LegalEntity, a)]),
            Some(&[a]),
            &[b]
        ));
        assert!(!decide_for(member(Vec::new(), &tenant), None, &[a]));
    }

    #[test]
    fn an_org_edit_grant_on_one_entity_never_borrows_the_reach_of_a_grant_in_another_domain() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        // Org edit on A, plus a tenant-wide grant elsewhere (audit view): the reader's reach is
        // the whole tenant, but the manage decision stops at A.
        let holder = member(manage(), &[(NodeKind::LegalEntity, a)]);
        assert!(decide_for(holder.clone(), None, &[a]));
        assert!(!decide_for(holder, None, &[b]));
        // The line with no scoped node of its own manages nothing, whatever the reach.
        assert!(!decide_for(member(manage(), &[]), None, &[a]));
        // Reading the whole company beside it does not take A away either.
        let here = BranchScope::single(console_kernel_core::BranchId::new());
        let grant =
            |feature, scope| EffectiveFeatureGrant::new(feature, PermissionLevel::Allow, scope);
        let reads_all = member(
            vec![
                grant(Feature::LegalEntityManage, here),
                grant(Feature::OrgChangeRead, BranchScope::All),
            ],
            &[(NodeKind::LegalEntity, a)],
        );
        assert!(decide_for(reads_all.clone(), None, &[a]));
        assert!(!decide_for(reads_all, None, &[b]));
        // A department node is not a legal entity or workplace reach.
        assert!(!decide_for(
            member(manage(), &[(NodeKind::Department, a)]),
            None,
            &[a]
        ));
    }

    #[test]
    fn a_grant_reaches_its_own_entity_or_workplace_only() {
        let (a, b, a_site) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let on_b = [b];
        // A grant on legal entity B works for anyone holding it (decisions #15.1, #15.3).
        assert!(decide(vec![Role::Executive], Some(&on_b), &[b]));
        // Nothing crosses without a grant (#15.4), and a new legal entity needs the tenant.
        assert!(!decide(vec![Role::Executive], Some(&on_b), &[a, a_site]));
        assert!(!decide(vec![Role::Executive], Some(&on_b), &[]));
        // A workplace grant reaches that workplace's records.
        assert!(decide(
            vec![Role::SuperAdmin],
            Some(&[a_site]),
            &[a, a_site]
        ));
    }
}
