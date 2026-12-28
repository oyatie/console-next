// SPDX-License-Identifier: LicenseRef-Proprietary
//! What is stored for one key: its history, and taking back a change that has not started yet.

use crate::authz::{authorize_change, authorize_somewhere, can_change};
use crate::error::ApiError;
use crate::{SettingsRestState, parse_key};
use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use console_platform_request_context::current_audit_context;
use console_settings_application::Actor;
use serde::Deserialize;
use uuid::Uuid;

/// History names who changed what and why: only those who may change settings there read it. It holds
/// rules and who set them, nothing from a personal record, so reading it is not a look at a person.
///
/// # Errors
/// Forbidden for everybody else.
pub fn authorize_history(
    principal: &Principal,
    resource_entities: &[Uuid],
) -> Result<(), KernelError> {
    if can_change(principal, resource_entities) {
        Ok(())
    } else {
        Err(KernelError::forbidden(
            "settings history is for those who may change the settings",
        ))
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct HistoryQuery {
    entity: Option<Uuid>,
}

pub(crate) async fn history(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
    Query(query): Query<HistoryQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let key = parse_key(&key)?;
    let history = state
        .store
        .history(principal.org_id, key, query.entity)
        .await?;
    authorize_history(&principal, &history.resource_entities)?;
    Ok(Json(serde_json::json!({ "items": history.items })))
}

/// Needs no signature: what is in force stays in force.
pub(crate) async fn cancel(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
    Path((key, id)): Path<(String, Uuid)>,
) -> Result<impl IntoResponse, ApiError> {
    parse_key(&key)?;
    authorize_somewhere(&principal)?;
    let audit = current_audit_context()
        .ok_or_else(|| KernelError::internal("request audit context is missing"))?;
    let actor = Actor {
        org: principal.org_id,
        user: principal.user_id,
    };
    state
        .store
        .cancel_planned(
            actor,
            (key, id),
            (audit.trace, audit.request),
            move |facts| authorize_change(&principal, facts),
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
