// SPDX-License-Identifier: LicenseRef-Proprietary
//! Applying, settling, archiving and cancelling a change act on every unit it touches, so
//! they need the actor's authority at each of those units, not only somewhere in the tenant.
use crate::*;
use console_platform_authz::{
    Feature, PermissionLevel, Role,
    access::{NodeKind, NodeRef},
    cedar_pbac::{
        actions::org_change_draft,
        visible::{DecisionFacts, EmployeePlacement, load_facts},
    },
    permission_for,
};
use std::str::FromStr;

/// Whether `feature` reaches every unit the change touches, for the apply doors and Home.
/// A built-in role holding the feature reaches every unit; otherwise [`covers`] decides.
pub(super) fn reaches(
    access: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    feature: Feature,
    target: &OrgChangeTarget,
    proposal: &[OrgProposalOp],
) -> bool {
    let by_role = access
        .roles()
        .iter()
        .filter_map(|role| Role::from_str(role).ok())
        .any(|role| permission_for(role, feature) == PermissionLevel::Allow);
    by_role || covers(access, org, actor, feature, target, proposal)
}

/// Whether `feature` reaches the change's target and every unit its proposal names: the
/// nodes the read rule judges, a unit judged where it is placed, or was last placed once
/// dissolved. A grant over the whole tenant reaches every unit; built-in roles keep the
/// role compatibility the draft decision gives them, as cancelling has always judged.
pub(super) fn covers(
    access: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    feature: Feature,
    target: &OrgChangeTarget,
    proposal: &[OrgProposalOp],
) -> bool {
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    if access.authorize(feature.as_str(), tenant).unwrap_or(false) {
        return true;
    }
    let Ok(target) = super::draft_admission::target_node(org, target) else {
        return false;
    };
    let mut nodes = vec![target];
    for op in proposal {
        let Ok(resources) = super::draft_admission::proposal_resources(org, op) else {
            return false;
        };
        nodes.extend(resources.into_iter().flatten());
    }
    let (actor, org_id) = (actor.to_string(), org.to_string());
    nodes.into_iter().all(|node| {
        let node = if node.kind == NodeKind::Department {
            EmployeePlacement {
                org_unit_id: Some(node.id),
                workplace_id: None,
                legal_entity_id: None,
            }
            .node(org, access)
        } else {
            node
        };
        // A unit the access engine cannot decide is one the actor does not reach.
        let holds = access.authorize(feature.as_str(), node).unwrap_or(false);
        org_change_draft::allowed(feature, &actor, &org_id, access.roles(), holds)
    })
}

/// Refuses `actor`, inside the transaction that holds the change's lock, unless `feature`
/// [`reaches`] every unit of `request`.
pub(super) async fn require(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    feature: Feature,
    request: &RequestRow,
) -> Result<(), PgOrgChangeError> {
    let access = load_facts(tx, org, *actor.as_uuid()).await?;
    if reaches(
        &access,
        org,
        actor,
        feature,
        &request.target,
        &request.proposal,
    ) {
        Ok(())
    } else {
        Err(refusal(feature).into())
    }
}

/// The missing-grant refusal, worded for the authority the door needs.
fn refusal(feature: Feature) -> KernelError {
    let message = if feature == Feature::OrgChangeApply {
        "role is not allowed to apply org changes"
    } else {
        "role is not allowed to draft org changes"
    };
    KernelError::forbidden(message).with_code("org_change.refuse.missing_grant")
}
