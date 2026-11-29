// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::access::require_run_in_tx;
use crate::lifecycle::{audit_event, run_detail_in_tx};
use crate::{PayrollRestState, RestError, principal_from_headers};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use console_payroll_adapter_postgres::{PayrollRunDetail, lifecycle};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalculateBody {
    wage_sources: Vec<lifecycle::wage_sources::WageSourceRow>,
}

pub(crate) async fn calculate_run(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Result<Response, RestError> {
    calculate(state, headers, run_id, None).await
}

pub(crate) async fn calculate_with_sources(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<CalculateBody>,
) -> Result<Response, RestError> {
    calculate(state, headers, run_id, Some(body)).await
}

async fn calculate(
    state: PayrollRestState,
    headers: HeaderMap,
    run_id: Uuid,
    body: Option<CalculateBody>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let detail = with_audits::<_, PayrollRunDetail, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let verified: Vec<Uuid> = if let Some(input) = body {
                lifecycle::wage_sources::record_wage_sources_in_tx(
                    tx,
                    run_id,
                    *actor.as_uuid(),
                    &input.wage_sources,
                )
                .await
                .map_err(RestError::from_lifecycle)?;
                input
                    .wage_sources
                    .iter()
                    .map(|row| row.employee_id)
                    .collect()
            } else {
                Vec::new()
            };
            let outcome = lifecycle::calculate_run_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            if !verified.is_empty() {
                lifecycle::wage_sources::confirm_calculated_in_tx(tx, run_id, &verified)
                    .await
                    .map_err(RestError::from_lifecycle)?;
            }
            let detail = run_detail_in_tx(tx, run_id).await?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.calculate",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "version": outcome.version,
                    "calculated_lines": outcome.calculated_lines,
                    "verified_wage_rows": verified.len(),
                    "blocked_lines": outcome.blocked_lines,
                    "exceptions_created": outcome.exceptions_created,
                })),
            )?;
            Ok((detail, vec![event]))
        })
    })
    .await?;
    Ok(Json(detail).into_response())
}
