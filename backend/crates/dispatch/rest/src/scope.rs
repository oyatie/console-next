// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub(super) async fn principal_from_headers(
    state: &DispatchRestState,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let verifier = state.jwt_verifier.as_ref().ok_or_else(|| {
        RestError::unavailable("JWT verification is not configured for dispatch API")
    })?;
    console_platform_request_context::resolve_principal(verifier, state.store.pool(), headers)
        .await
        .map_err(rest_error_from_request_context)
}

fn rest_error_from_request_context(
    err: console_platform_request_context::RequestContextError,
) -> RestError {
    match err {
        console_platform_request_context::RequestContextError::VerifierUnavailable => {
            RestError::unavailable("JWT verification is not configured for dispatch API")
        }
        console_platform_request_context::RequestContextError::WrongTokenTier => {
            RestError::from_kernel(KernelError::forbidden(
                "token tier is not valid for this route",
            ))
        }
        console_platform_request_context::RequestContextError::AccessScope(error) => {
            RestError::from_kernel(error)
        }
        console_platform_request_context::RequestContextError::MissingOrg => {
            RestError::from_kernel(KernelError::internal(
                "no tenant context is bound to the current request",
            ))
        }
        console_platform_request_context::RequestContextError::MissingBearer => {
            RestError::unauthorized("missing or malformed bearer token")
        }
        console_platform_request_context::RequestContextError::InvalidToken => {
            RestError::unauthorized("invalid bearer token")
        }
        console_platform_request_context::RequestContextError::InvalidClaim(message) => {
            RestError::unauthorized(format!("token claim is invalid: {message}"))
        }
        error => RestError::from_kernel(error.into()),
    }
}

pub(super) fn queue_audience(
    principal: &Principal,
) -> Result<console_kernel_core::BranchAudience, RestError> {
    let audience =
        console_platform_authz::feature_branches(principal, &[Feature::WorkOrderReadAll])
            .map_err(RestError::from_kernel)?;
    if audience.is_empty() {
        return Err(RestError::from_kernel(KernelError::forbidden(
            "dispatch queue has no authorized branches",
        )));
    }
    Ok(audience)
}
