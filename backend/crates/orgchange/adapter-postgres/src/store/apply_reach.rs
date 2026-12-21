// SPDX-License-Identifier: LicenseRef-Proprietary
//! Applying, settling and archiving a change act on every unit it touches, so they need the
//! actor's authority at each of those units, not only somewhere in the tenant.
use crate::*;
use console_platform_authz::{
    Feature, PermissionLevel, Role,
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::{DecisionFacts, load_facts},
    permission_for,
};
use std::str::FromStr;

/// Whether `feature` reaches the change's target and every unit its proposal names. A
/// built-in role holding the feature and a grant over the whole tenant reach every unit.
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
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    // A unit the access engine cannot place or decide is one the actor does not reach.
    by_role
        || access.authorize(feature.as_str(), tenant).unwrap_or(false)
        || (super::draft_admission::allows(access, org, actor, feature, target).unwrap_or(false)
            && super::draft_admission::proposal_allows(access, org, actor, feature, proposal)
                .unwrap_or(false))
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
        Err(
            KernelError::forbidden("role is not allowed to apply org changes")
                .with_code("org_change.refuse.missing_grant")
                .into(),
        )
    }
}
