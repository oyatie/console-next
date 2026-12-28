// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employee-link requests waiting for a second person, for the holders of login management over those logins.

use crate::authz::authorize_org_manage;
use crate::context::resolve_request_principal;
use crate::error::RestError;
use crate::state::IdentityRestState;
use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use console_identity_adapter_postgres::account_link_waiting::WaitingAccountLink;
use console_kernel_core::{ErrorKind, KernelError, UserId};
use console_platform_authz::{Feature, Principal, account_scope};

/// The requests about logins inside the caller's own scope.
async fn visible(
    state: &IdentityRestState,
    principal: &Principal,
    request: Option<uuid::Uuid>,
) -> Result<Vec<WaitingAccountLink>, RestError> {
    authorize_org_manage(principal, Feature::UserManage)?;
    let scope = account_scope(principal);
    let mut items = state
        .store
        .waiting_account_links(request)
        .await
        .map_err(RestError::from_store)?;
    if !scope.is_all() {
        // shortcut: one read per waiting request, move the scope into the query when a company has hundreds waiting.
        let mut seen = Vec::new();
        for item in items {
            match state
                .store
                .get_user(UserId::from_uuid(item.user_id), &scope)
                .await
            {
                Ok(_) => seen.push(item),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(RestError::from_store(error)),
            }
        }
        items = seen;
    }
    Ok(items)
}

pub(crate) async fn list(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    let items = visible(&state, &principal, None).await?;
    Ok(Json(serde_json::json!({ "items": items })))
}

pub(crate) async fn cancel(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
) -> Result<StatusCode, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    let waiting = visible(&state, &principal, Some(id))
        .await?
        .pop()
        .ok_or_else(|| {
            RestError::from_kernel(KernelError::not_found("no such request is waiting"))
        })?;
    state
        .store
        .cancel_account_link(principal.user_id, waiting)
        .await
        .map_err(RestError::from_store)?;
    Ok(StatusCode::NO_CONTENT)
}
