// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{DocsRestState, RestError, rest_error_from_request_context};
use axum::http::HeaderMap;
use console_kernel_core::KernelError;
use console_platform_authz::{Feature, Principal, permit_organization};

pub(super) enum EvidenceAccess {
    Inspect,
    ManageHold,
    Register,
}

impl EvidenceAccess {
    pub(super) async fn actor(
        self,
        state: &DocsRestState,
        headers: &HeaderMap,
    ) -> Result<Principal, RestError> {
        let verifier = state.jwt_verifier.as_ref().ok_or_else(|| {
            RestError::unavailable("JWT verification is not configured for evidence API")
        })?;
        let principal = console_platform_request_context::resolve_principal(
            verifier,
            state.docs.pool(),
            headers,
        )
        .await
        .map_err(rest_error_from_request_context)?;
        self.require(&principal).map_err(RestError::from_kernel)?;
        Ok(principal)
    }

    pub(super) fn require(self, actor: &Principal) -> Result<(), KernelError> {
        match self {
            Self::Inspect => permit_organization(actor, Feature::EvidenceAttach),
            Self::ManageHold => permit_organization(actor, Feature::RoleManage),
            Self::Register => {
                Self::ManageHold.require(actor)?;
                Self::Inspect.require(actor)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_kernel_core::{BranchScope, OrgId, UserId};
    use console_platform_authz::{EffectiveFeatureGrant, PermissionLevel, Role};

    #[test]
    fn evidence_intake_requires_both_org_wide_grants() {
        for (can_read, can_manage) in [(false, false), (true, false), (false, true), (true, true)] {
            let grants = [
                (Feature::EvidenceAttach, can_read),
                (Feature::RoleManage, can_manage),
            ]
            .into_iter()
            .filter(|(_, held)| *held)
            .map(|(feature, _)| {
                EffectiveFeatureGrant::new(feature, PermissionLevel::Allow, BranchScope::All)
            })
            .collect();
            let actor = Principal::new(
                UserId::new(),
                OrgId::one(),
                [Role::Member].into(),
                BranchScope::All,
            )
            .with_effective_feature_grants(grants);
            assert_eq!(EvidenceAccess::Inspect.require(&actor).is_ok(), can_read);
            assert_eq!(
                EvidenceAccess::Register.require(&actor).is_ok(),
                can_read && can_manage
            );
        }
    }
}
