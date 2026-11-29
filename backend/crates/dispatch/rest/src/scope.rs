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

pub(super) fn authorized_feature_scope(
    principal: &Principal,
    feature: Feature,
) -> Result<BranchScope, RestError> {
    let builtin_allows = principal
        .roles
        .iter()
        .any(|role| permission_for(*role, feature) == PermissionLevel::Allow);
    let custom_scope = custom_feature_scope(&principal.effective_feature_grants, feature);
    let scope = match (builtin_allows, custom_scope) {
        (true, _) => principal.branch_scope.clone(),
        (false, Some(scope)) => principal.branch_scope.intersect(&scope),
        (false, None) => BranchScope::none(),
    };
    if scope.is_empty() {
        return Err(RestError::from_kernel(KernelError::forbidden(
            "principal has no authorized branch scope for feature",
        )));
    }
    Ok(scope)
}

fn custom_feature_scope(grants: &[EffectiveFeatureGrant], feature: Feature) -> Option<BranchScope> {
    let mut branches = BTreeSet::new();
    for grant in grants {
        if grant.feature != feature || grant.permission != PermissionLevel::Allow {
            continue;
        }
        match &grant.branch_scope {
            BranchScope::All => return Some(BranchScope::All),
            BranchScope::Branches(values) => branches.extend(values),
        }
    }
    (!branches.is_empty()).then_some(BranchScope::Branches(branches))
}
