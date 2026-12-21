// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;
use console_platform_authz::{
    Feature,
    cedar_pbac::{actions::org_change_cancel, visible::DecisionFacts},
};

pub(super) async fn admit(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    request: &RequestRow,
    access: &DecisionFacts,
    confined: bool,
) -> Result<(), PgOrgChangeError> {
    // Every unit the change touches, as the apply doors judge it.
    let holds = |feature| {
        super::apply_reach::reaches(
            access,
            org,
            actor,
            feature,
            &request.target,
            &request.proposal,
        )
    };
    let holds_permission = holds(Feature::OrgChangeDraft);
    // The grant the org-change administration routes check (archive, scheduled cancel).
    let administers = holds(Feature::OrgChangeApply);
    let in_approval = request.status == OrgChangeStatus::InApproval;
    let actor_is_drafter = request.drafted_by == *actor.as_uuid();
    // Beyond the caller's read grants a request is missing, as on every read; its drafter still withdraws it.
    if confined
        && !actor_is_drafter
        && confined_people(access)?.is_some()
        && !super::draft_admission::reads_request(access, org, &request.target, &request.proposal)?
    {
        return Err(super::draft_admission::concealed().into());
    }
    org_change_cancel::enforce(
        &actor.to_string(),
        &org.to_string(),
        &org.to_string(),
        org_change_cancel::Facts {
            holds_permission,
            actor_is_drafter,
            in_approval,
            administers,
        },
    )?;
    may_touch_scheduled(tx, org, request, administers).await?;
    Ok(())
}
