// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::{context::resolve_request_principal, error::RestError, state::IdentityRestState};
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::HeaderMap,
    response::IntoResponse,
};
use console_identity_application::MyAccessLogQuery;
use console_platform_authz::Principal;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(crate) struct ListParams {
    cursor: Option<String>,
    limit: Option<i64>,
}

pub(crate) async fn list(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    let page = state
        .store
        .list_my_access_log(
            &principal,
            MyAccessLogQuery {
                limit: params.limit,
                cursor: params.cursor,
            },
        )
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(page))
}
