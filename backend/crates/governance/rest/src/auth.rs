// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::extract::Extension;
use axum::http::HeaderMap;
use console_platform_authz::{Action, Feature, Principal, authorize_org_wide};

use crate::{GovernanceRestState, RestError, rest_error_from_request_context};

/// Governance is an org-scoped admin surface (config / override / four-eyes), so
/// it requires org-wide authority or an org-wide custom grant.
pub(crate) async fn authorize_governance(
    state: &GovernanceRestState,
    principal: Option<Extension<Principal>>,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let principal = match principal {
        Some(Extension(principal)) => principal,
        None => principal_from_headers(state, headers).await?,
    };
    authorize_org_wide(&principal, Action::new(Feature::RoleManage))
        .map_err(RestError::from_kernel)?;
    Ok(principal)
}

async fn principal_from_headers(
    state: &GovernanceRestState,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let verifier = state.jwt_verifier.as_ref().ok_or_else(|| {
        RestError::unavailable("JWT verification is not configured for governance API")
    })?;
    console_platform_request_context::resolve_principal(verifier, state.store.pool(), headers)
        .await
        .map_err(rest_error_from_request_context)
}
