// SPDX-License-Identifier: LicenseRef-Proprietary
//! The one way to a step decision, shared by this crate's route and the
//! approval document.
use crate::*;

/// The one way to a step decision: this route's permission floor, command
/// and refusals, for a caller that already holds the request's principal
/// (the approval document decides through it).
///
/// # Errors
/// The refusal the step-decision route answers with.
pub async fn decide_step_as(
    store: &PgOrgChangeStore,
    principal: &Principal,
    id: Uuid,
    step_id: Uuid,
    command: console_orgchange_domain::StepDecisionCommand,
) -> Result<console_orgchange_domain::OrgChangeDetail, OrgChangeRefusal> {
    if let Err(err) = allow_approve(principal) {
        let delegated = store
            .has_active_org_change_delegation(principal.user_id)
            .await
            .map_err(RestError::store)?;
        if !delegated {
            return Err(err);
        }
    }
    // A request beyond a confined caller's grants answers as an unknown id, before its row is
    // locked; a built-in role reads every request, so a refusal discloses nothing to it.
    if confined(principal) {
        store
            .reveal_decision(principal.user_id, id)
            .await
            .map_err(RestError::store)?;
    }
    store
        .decide_step_command(principal.user_id, id, step_id, command)
        .await
        .map_err(RestError::store)
}
