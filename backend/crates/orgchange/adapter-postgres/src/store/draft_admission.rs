// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;
use console_platform_authz::{
    Feature,
    access::{NodeKind, NodeRef},
    cedar_pbac::{
        actions::org_change_draft,
        visible::{DecisionFacts, load_facts},
    },
};

pub(super) fn concealed() -> KernelError {
    KernelError::not_found("org-change request was not found")
        .with_code("org_change.refuse.missing_grant")
}

pub(super) fn allows(
    access: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    feature: Feature,
    target: &OrgChangeTarget,
) -> Result<bool, PgOrgChangeError> {
    allows_resource(
        access,
        org,
        actor,
        feature,
        target_node(access, org, target.kind, &target.target_ref)?,
    )
}

/// Whether a confined reader's `org_change_read` grants reach every node a
/// request touches: its target and each unit its proposal names.
pub(super) fn reads_request(
    access: &DecisionFacts,
    org: OrgId,
    target: &OrgChangeTarget,
    proposal: &[OrgProposalOp],
) -> Result<bool, PgOrgChangeError> {
    let Ok(nodes) = request_nodes(access, org, target.kind, &target.target_ref, proposal) else {
        return Ok(false);
    };
    for node in nodes {
        let reached = if node.kind == NodeKind::Department {
            sees_unit(access, org, node.id)?
        } else {
            access
                .authorize(Feature::OrgChangeRead.as_str(), node)
                .map_err(|e| KernelError::internal(format!("org read scope unavailable: {e}")))?
        };
        if !reached {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) type RequestNodes = std::collections::BTreeSet<NodeRef>;

/// A request always has a target, including when the proposal is empty. Both
/// endpoints of a move and the parent of a new unit are separate resources.
/// `tree` is any snapshot of the tenant: it tells a workplace from a unit.
pub(super) fn request_nodes(
    tree: &DecisionFacts,
    org: OrgId,
    kind: TargetKind,
    target_ref: &str,
    proposal: &[OrgProposalOp],
) -> Result<RequestNodes, PgOrgChangeError> {
    let mut nodes = RequestNodes::from([target_node(tree, org, kind, target_ref)?]);
    for op in proposal {
        nodes.extend(proposal_resources(org, op)?.into_iter().flatten());
    }
    Ok(nodes)
}

impl RequestRow {
    pub(super) fn nodes(
        &self,
        tree: &DecisionFacts,
        org: OrgId,
    ) -> Result<RequestNodes, PgOrgChangeError> {
        request_nodes(
            tree,
            org,
            self.target.kind,
            &self.target.target_ref,
            &self.proposal,
        )
    }
}

fn target_node(
    tree: &DecisionFacts,
    org: OrgId,
    kind: TargetKind,
    target_ref: &str,
) -> Result<NodeRef, PgOrgChangeError> {
    Ok(match kind {
        TargetKind::OrgUnit | TargetKind::Site | TargetKind::Entity => {
            let id = Uuid::parse_str(target_ref).map_err(|_| concealed())?;
            let workplace = NodeRef {
                kind: NodeKind::Workplace,
                id,
            };
            NodeRef {
                kind: if kind == TargetKind::Entity {
                    NodeKind::LegalEntity
                } else if kind == TargetKind::OrgUnit && id == *org.as_uuid() {
                    NodeKind::Tenant
                } else if kind == TargetKind::Site && tree.knows(workplace) {
                    // A SITE target may name the workplace itself rather than its unit.
                    NodeKind::Workplace
                } else {
                    NodeKind::Department
                },
                id,
            }
        }
        // Legacy region/branch changes have no node in the canonical grant tree.
        TargetKind::Region | TargetKind::Branch => NodeRef {
            kind: NodeKind::Tenant,
            id: *org.as_uuid(),
        },
    })
}

fn allows_resource(
    access: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    feature: Feature,
    resource: NodeRef,
) -> Result<bool, PgOrgChangeError> {
    let holds = access
        .authorize(feature.as_str(), resource)
        .map_err(|_| concealed())?;
    Ok(org_change_draft::allowed(
        feature,
        &actor.to_string(),
        &org.to_string(),
        access.roles(),
        holds,
    ))
}

pub(super) fn proposal_allows(
    access: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    feature: Feature,
    proposal: &[OrgProposalOp],
) -> Result<bool, PgOrgChangeError> {
    for op in proposal {
        for resource in proposal_resources(org, op)?.into_iter().flatten() {
            if !allows_resource(access, org, actor, feature, resource)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub(super) fn proposal_resources(
    org: OrgId,
    op: &OrgProposalOp,
) -> Result<[Option<NodeRef>; 2], PgOrgChangeError> {
    let tenant = || NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    let unit = |id| NodeRef {
        kind: if id == *org.as_uuid() {
            NodeKind::Tenant
        } else {
            NodeKind::Department
        },
        id,
    };
    let resources = match op {
        OrgProposalOp::CreateRegion { .. }
        | OrgProposalOp::RenameRegion { .. }
        | OrgProposalOp::DeactivateRegion { .. }
        | OrgProposalOp::CreateBranch { .. }
        | OrgProposalOp::RenameBranch { .. }
        | OrgProposalOp::DeactivateBranch { .. }
        | OrgProposalOp::CreateSite { .. }
        | OrgProposalOp::UpdateSite { .. } => [Some(tenant()), None],
        OrgProposalOp::ReassignOrgUnit {
            from_org_unit,
            to_org_unit,
            ..
        } => [
            Some(unit(
                Uuid::parse_str(from_org_unit.trim()).map_err(|_| concealed())?,
            )),
            Some(unit(
                Uuid::parse_str(to_org_unit.trim()).map_err(|_| concealed())?,
            )),
        ],
        OrgProposalOp::CreateOrgUnit { parent_id, .. } => {
            [Some(parent_id.map_or_else(tenant, unit)), None]
        }
        OrgProposalOp::RenameOrgUnit { org_unit_id, .. } => [Some(unit(*org_unit_id)), None],
        OrgProposalOp::MoveOrgUnit {
            org_unit_id,
            parent_id,
        } => [Some(unit(*org_unit_id)), Some(unit(*parent_id))],
        OrgProposalOp::DissolveOrgUnit {
            org_unit_id,
            merged_into,
        } => [Some(unit(*org_unit_id)), merged_into.map(unit)],
    };
    Ok(resources)
}

pub(super) fn require_proposal(
    access: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    proposal: &[OrgProposalOp],
) -> Result<(), PgOrgChangeError> {
    if proposal_allows(access, org, actor, Feature::OrgChangeDraft, proposal)? {
        Ok(())
    } else {
        Err(concealed().into())
    }
}

pub(super) fn require(
    access: &DecisionFacts,
    org: OrgId,
    actor: UserId,
    target: &OrgChangeTarget,
) -> Result<(), PgOrgChangeError> {
    if allows(access, org, actor, Feature::OrgChangeDraft, target)? {
        Ok(())
    } else {
        Err(concealed().into())
    }
}

pub(super) async fn lock(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    id: Uuid,
) -> Result<(RequestRow, DecisionFacts), PgOrgChangeError> {
    let access = load_facts(tx, org, *actor.as_uuid()).await?;
    let request = lock_request(tx, id).await.map_err(|error| match error {
        PgOrgChangeError::Domain(error) => {
            // A stored request this release cannot parse is answered as a missing one.
            if error.kind != ErrorKind::NotFound {
                tracing::warn!(request = %id, error = %error, "org-change request skipped: its stored form does not parse");
            }
            concealed().into()
        }
        error => error,
    })?;
    Ok((request, access))
}

/// A returned request is its drafter's to revise and resubmit, so an approver who
/// also drafts cannot rewrite the proposal they will decide again.
pub(super) fn require_drafter_of_returned(
    request: &RequestRow,
    actor: UserId,
) -> Result<(), PgOrgChangeError> {
    if request.status == OrgChangeStatus::Returned && request.drafted_by != *actor.as_uuid() {
        return Err(
            KernelError::forbidden("only the drafter revises a returned request")
                .with_code("org_change.refuse.not_drafter")
                .into(),
        );
    }
    Ok(())
}
