// SPDX-License-Identifier: LicenseRef-Proprietary
//! Branch-scoped operations use the authenticated session ceiling and currently
//! effective grants. Dated grants are separate and require a time-aware door.
use crate::access::NodeKind;
use crate::{Action, Feature, Principal, decide};
use console_kernel_core::{BranchAudience, BranchId, KernelError};
use policy::{Decision, Target};

mod consulting;
mod policy;

fn refused() -> KernelError {
    KernelError::forbidden("feature is outside the authorized scope")
}

fn permit(principal: &Principal, action: Action, target: Target) -> Result<(), KernelError> {
    if principal.support.is_some() {
        return decide::support_permission(principal, action);
    }
    if !decide::feature_available_in_v1(action.feature()) {
        return Err(refused());
    }
    let decision = Decision {
        membership: principal.session_branches(),
        principal,
    };
    if decision.allows(action, target, None)? {
        return Ok(());
    }
    for grant in principal
        .effective_feature_grants
        .iter()
        .filter(|grant| grant.feature == action.feature())
    {
        if decision.allows(action, target, Some((&grant.audience(), grant.permission)))? {
            return Ok(());
        }
    }
    Err(refused())
}

/// Decide an operation for its actual resource branch.
pub fn permit_branch(
    principal: &Principal,
    action: impl Into<Action>,
    branch: BranchId,
) -> Result<(), KernelError> {
    permit(principal, action.into(), Target::Branch(branch))
}
/// Decide an operation whose effects span the entire tenant.
pub fn permit_organization(
    principal: &Principal,
    action: impl Into<Action>,
) -> Result<(), KernelError> {
    permit(principal, action.into(), Target::Organization)
}
/// Decide an operation that counts for the whole company by where its own right is held. The data its
/// holder reads besides, which [`permit_organization`] asks as well, takes nothing away: a right to
/// manage access moves no data scope, so one workplace's records beside it narrow the session.
pub fn permit_company_wide(principal: &Principal, feature: Feature) -> Result<(), KernelError> {
    permit_organization(principal, feature).or_else(|refused| {
        let everywhere = principal.support.is_none()
            && (principal.scopes_for(feature)).any(|held| held.kind == NodeKind::Tenant);
        if everywhere { Ok(()) } else { Err(refused) }
    })
}
/// Decide an operation on a resource with no branch; a single grant must cover the full session.
pub fn permit_capability(
    principal: &Principal,
    action: impl Into<Action>,
) -> Result<(), KernelError> {
    permit(principal, action.into(), Target::Capability)
}

/// Union the intersections Cedar permits for the requested operational features.
pub fn feature_branches(
    principal: &Principal,
    features: &[Feature],
) -> Result<BranchAudience, KernelError> {
    let decision = Decision {
        membership: principal.session_branches(),
        principal,
    };
    let mut admitted = BranchAudience::none();
    for &feature in features {
        let action = Action::from(feature);
        if principal.support.is_some() {
            if decide::support_permission(principal, action).is_ok() {
                return Ok(decision.membership);
            }
            continue;
        }
        if !decide::feature_available_in_v1(feature) {
            continue;
        }
        if decision.allows(action, Target::Rows, None)? {
            return Ok(decision.membership);
        }
        for grant in principal
            .effective_feature_grants
            .iter()
            .filter(|grant| grant.feature == feature)
        {
            let scope = grant.audience();
            if decision.allows(action, Target::Rows, Some((&scope, grant.permission)))? {
                admitted = admitted.union(&decision.membership.intersect(&scope));
            }
        }
    }
    if admitted.is_empty() {
        Err(refused())
    } else {
        Ok(admitted)
    }
}

/// Consulting records have no branch. A governed tenant-node grant confers
/// access only to these two actions, separately from built-in organization access.
pub fn permit_consulting(principal: &Principal, feature: Feature) -> Result<(), KernelError> {
    if !matches!(feature, Feature::ConsultingManage | Feature::ConsultingRead) {
        return Err(refused());
    }
    if consulting::governed(principal, feature)? {
        return Ok(());
    }
    if !principal.session_branches().is_all() {
        return Err(refused());
    }
    permit_organization(principal, feature)
}

#[cfg(test)]
#[path = "operational/parity_tests.rs"]
mod tests;
