// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use console_payroll_adapter_postgres::provisional_settlement::{
    ProvisionalSettlementReport, provisional_settlement_in_tx,
};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use uuid::Uuid;

use crate::access::require_run_in_tx;
use crate::lifecycle::audit_event;
use crate::{PayrollRestState, RestError, principal_from_headers};

pub(crate) async fn get_provisional_settlement(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Result<Response, RestError> {
    if !state.is_released("payroll-retro") && !state.is_released("payroll-exports") {
        return Err(RestError::new(
            StatusCode::FORBIDDEN,
            "feature_not_released",
            "the provisional settlement statement is not released yet",
        ));
    }
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let report =
        with_audits::<_, Option<ProvisionalSettlementReport>, RestError>(&pool, org, move |tx| {
            Box::pin(async move {
                require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
                let report = provisional_settlement_in_tx(tx, run_id)
                    .await
                    .map_err(RestError::from_store)?;
                let events = if report.is_some() {
                    vec![audit_event(
                        actor,
                        org,
                        "payroll_run.provisional_settlement_read",
                        "payroll_draft_run",
                        run_id,
                        None,
                    )?]
                } else {
                    Vec::new()
                };
                Ok((report, events))
            })
        })
        .await?;
    let report = report
        .ok_or_else(|| RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found"))?;
    Ok(Json(report).into_response())
}
