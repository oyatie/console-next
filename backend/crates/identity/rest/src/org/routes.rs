use crate::authz::authorize_org_manage;
use crate::context::resolve_request_principal;
use crate::error::RestError;
use crate::state::IdentityRestState;
use axum::Json;
use axum::extract::Extension;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use console_kernel_core::KernelError;
use console_platform_authz::{Feature, Principal};

// ---------------------------------------------------------------------------
// Region handlers
// ---------------------------------------------------------------------------

pub(crate) async fn list_regions(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    // Any authenticated user may read the org tree (needed to populate pickers).
    authorize_org_manage(&principal, Feature::Login)?;
    let regions = state
        .store
        .list_regions()
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(regions))
}

// ---------------------------------------------------------------------------
// Branch handlers
// ---------------------------------------------------------------------------

pub(crate) async fn list_branches(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    // Any authenticated user may read the branch list (org pickers + support
    // triage), as far as their grants reach.
    authorize_org_manage(&principal, Feature::Login)?;
    let branches: Vec<_> = state
        .store
        .list_branches()
        .await
        .map_err(RestError::from_store)?
        .into_iter()
        .filter(|b| sees(&principal, b.id))
        .collect();
    Ok(Json(branches))
}

/// A caller whose grants stop short of the tenant sees only the branches they reach. Support,
/// ops, a whole-tenant reach and an account with no grants keep the whole list the pickers use.
fn sees(principal: &Principal, branch: console_kernel_core::BranchId) -> bool {
    principal.support.is_some()
        || principal.is_tenant_ops
        || principal.scope_grants.is_empty()
        || principal.branch_scope.allows(branch)
}

// Get-one for an org-unit (branch) pin panel. Same non-sensitive read
// gate as the list; org-RLS scopes it to the caller's org. No audit — this is
// org-structure metadata, not PII. It filters the branch list rather than
// adding a get-one store method because branch counts are small.
pub(crate) async fn get_branch(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    authorize_org_manage(&principal, Feature::Login)?;
    let branch = state
        .store
        .list_branches()
        .await
        .map_err(RestError::from_store)?
        .into_iter()
        .find(|b| b.id.as_uuid() == &id && sees(&principal, b.id))
        .ok_or_else(|| RestError::from_kernel(KernelError::not_found("branch was not found")))?;
    Ok(Json(branch))
}
