// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use console_payroll_adapter_postgres::lifecycle::{ConfirmAll, resolve_all_in_tx};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde_json::json;
use uuid::Uuid;

use crate::access::require_run_in_tx;
use crate::lifecycle::audit_event;
use crate::{PayrollRestState, RestError, principal_from_headers};

/// One answer for everyone whose question needs no figure any more, by the counts the caller saw.
pub(crate) async fn confirm_exceptions(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(shown): Json<ConfirmAll>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let confirmed = with_audits::<_, usize, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let ids = resolve_all_in_tx(tx, run_id, *actor.as_uuid(), &shown)
                .await
                .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.exceptions_confirm",
                "payroll_draft_run",
                run_id,
                Some(json!({ "settled": shown, "exception_ids": ids })),
            )?;
            Ok((ids.len(), vec![event]))
        })
    })
    .await?;
    Ok(Json(json!({ "confirmed": confirmed })).into_response())
}
