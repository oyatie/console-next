use crate::error::RestError;
use crate::state::IdentityRestState;
use axum::extract::Extension;
use axum::http::HeaderMap;
use console_kernel_core::KernelError;
use console_platform_authz::Principal;

// ---------------------------------------------------------------------------
// Principal extraction
// ---------------------------------------------------------------------------

pub(crate) async fn resolve_request_principal(
    state: &IdentityRestState,
    principal: Option<Extension<Principal>>,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    if let Some(Extension(principal)) = principal {
        return Ok(principal);
    }
    principal_from_headers(state, headers).await
}

pub(crate) async fn principal_from_headers(
    state: &IdentityRestState,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let verifier = state.jwt_verifier.as_ref().ok_or_else(|| {
        RestError::unavailable("JWT verification is not configured for identity API")
    })?;
    console_platform_request_context::resolve_principal(verifier, state.pool(), headers)
        .await
        .map_err(rest_error_from_request_context)
}

pub(crate) fn rest_error_from_request_context(
    err: console_platform_request_context::RequestContextError,
) -> RestError {
    match err {
        console_platform_request_context::RequestContextError::VerifierUnavailable => {
            RestError::unavailable("JWT verification is not configured for identity API")
        }
        console_platform_request_context::RequestContextError::WrongTokenTier => {
            RestError::unauthorized("token tier is not valid for this route")
        }
        console_platform_request_context::RequestContextError::AccessScope(error) => {
            RestError::from_kernel(error)
        }
        console_platform_request_context::RequestContextError::BranchScope(message)
        | console_platform_request_context::RequestContextError::EffectivePolicy(message) => {
            RestError::from_kernel(KernelError::internal(message))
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
    }
}
