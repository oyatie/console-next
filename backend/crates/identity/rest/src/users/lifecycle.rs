//! Account (de)activation: the ops account is never deactivated
//! (governance-22), nor is the caller's own account.

use crate::authz::authorize_org_manage;
use crate::context::resolve_request_principal;
use crate::error::RestError;
use crate::policy::step_up::verify_step_up;
use crate::state::IdentityRestState;
use crate::users::authz::refuse_ops_target;
use crate::users::dto::DeactivateUserRequest;
use axum::Json;
use axum::extract::Extension;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use console_identity_application::ActivateUserCommand;
use console_identity_application::DeactivateUserCommand;
use console_kernel_core::KernelError;
use console_kernel_core::TraceContext;
use console_kernel_core::UserId;
use console_platform_authz::account_scope;
use console_platform_authz::{AccountReach, Feature, Principal};
use console_platform_request_context::{WORKS_ELSEWHERE, reach_login};
use time::OffsetDateTime;

pub(crate) async fn deactivate_user(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
    body: Option<Json<DeactivateUserRequest>>,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    let target_id = UserId::from_uuid(id);
    authorize_org_manage(&principal, Feature::UserManage)?;
    // Target must be within the caller's scope (IDOR).
    let scope = account_scope(&principal);
    ensure_manages_login(&state, &principal, id, "user.deactivate").await?;
    let target = state
        .store
        .get_user(target_id, &scope)
        .await
        .map_err(RestError::from_store)?;
    refuse_ops_target(target.is_tenant_ops)?;
    if target_id == principal.user_id {
        return Err(RestError::new(
            StatusCode::CONFLICT,
            "own_account_refused",
            "cannot deactivate your own account",
        ));
    }
    // Deactivation deletes every passkey of the target and ends their
    // sessions: a stolen bearer token alone must not lock people out (or
    // clear the way for a fresh sign-in code).
    verify_step_up(
        &state,
        &principal,
        body.and_then(|Json(body)| body.step_up),
        "deactivating an account requires a fresh passkey step-up",
    )
    .await?;
    let summary = state
        .store
        .deactivate_user(DeactivateUserCommand {
            actor: principal.user_id,
            scope,
            user_id: target_id,
            trace: TraceContext::generate(),
            occurred_at: OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(summary))
}

pub(crate) async fn activate_user(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    let target_id = UserId::from_uuid(id);
    if target_id == principal.user_id {
        return Err(RestError::bad_request("cannot activate your own account"));
    }
    authorize_org_manage(&principal, Feature::UserManage)?;
    // Target must be within the caller's scope (IDOR), including archived users.
    ensure_manages_login(&state, &principal, id, "user.activate").await?;
    let summary = state
        .store
        .activate_user(ActivateUserCommand {
            actor: principal.user_id,
            scope: account_scope(&principal),
            user_id: target_id,
            trace: TraceContext::generate(),
            occurred_at: OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(summary))
}

/// The answer is the one for an unknown account, so it does not tell that this person has a login.
pub(super) async fn ensure_manages_login(
    state: &IdentityRestState,
    principal: &Principal,
    account: uuid::Uuid,
    attempt: &'static str,
) -> Result<(), RestError> {
    let reach = reach_login(state.pool(), principal, account, attempt)
        .await
        .map_err(|error| RestError::from_store(error.into()))?;
    match reach {
        AccountReach::Managed => Ok(()),
        AccountReach::Outside => Err(RestError::from_kernel(KernelError::not_found(
            "user not found",
        ))),
        AccountReach::Shared => Err(works_elsewhere()),
    }
}

pub(super) fn works_elsewhere() -> RestError {
    RestError::new(StatusCode::FORBIDDEN, WORKS_ELSEWHERE.0, WORKS_ELSEWHERE.1)
}
