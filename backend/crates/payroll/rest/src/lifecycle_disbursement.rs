// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use console_payroll_adapter_postgres::lifecycle::{self, Disbursement};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::access::{require_run_in_tx, require_run_to_disburse_in_tx};
use crate::lifecycle::audit_event;
use crate::lifecycle_step_up::{StepUpAssertionRequest, require_run_and_optional_step_up};
use crate::{PayrollRestState, RestError, principal_from_headers};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScheduleDisbursementBody {
    scheduled_at: String,
    #[serde(default)]
    step_up: Option<StepUpAssertionRequest>,
}

pub(crate) async fn schedule_disbursement(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<ScheduleDisbursementBody>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    require_run_and_optional_step_up(
        &state,
        &principal,
        run_id,
        body.step_up,
        "disbursement scheduling",
    )
    .await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let disbursement = with_audits::<_, Disbursement, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let scheduled_at =
                OffsetDateTime::parse(&body.scheduled_at, &Rfc3339).map_err(|err| {
                    RestError::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "validation",
                        format!("scheduled_at must be an RFC 3339 timestamp: {err}"),
                    )
                })?;
            if scheduled_at <= OffsetDateTime::now_utc() {
                return Err(RestError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation",
                    "scheduled_at must be in the future",
                ));
            }

            let disbursement = lifecycle::schedule_disbursement_in_tx(tx, run_id, scheduled_at)
                .await
                .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.disburse_schedule",
                "payroll_disbursement",
                disbursement.id,
                Some(json!({ "run_id": run_id, "scheduled_at": body.scheduled_at })),
            )?;
            Ok((disbursement, vec![event]))
        })
    })
    .await?;
    Ok((StatusCode::CREATED, Json(disbursement)).into_response())
}

#[derive(Debug, Deserialize)]
pub(crate) struct AttestDisbursementBody {
    status: String,
    reason: Option<String>,
    #[serde(default)]
    step_up: Option<StepUpAssertionRequest>,
}

pub(crate) async fn attest_disbursement(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<AttestDisbursementBody>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    require_run_and_optional_step_up(
        &state,
        &principal,
        run_id,
        body.step_up,
        "disbursement attestation",
    )
    .await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let disbursement = with_audits::<_, Disbursement, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_to_disburse_in_tx(tx, org, actor, run_id, &body.status).await?;
            let disbursement = lifecycle::attest_disbursement_in_tx(
                tx,
                run_id,
                *actor.as_uuid(),
                &body.status,
                body.reason.as_deref(),
            )
            .await
            .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.disburse_attest",
                "payroll_disbursement",
                disbursement.id,
                Some(json!({
                    "run_id": run_id,
                    "status": body.status,
                    "reason": body.reason,
                })),
            )?;
            Ok((disbursement, vec![event]))
        })
    })
    .await?;
    Ok(Json(disbursement).into_response())
}
