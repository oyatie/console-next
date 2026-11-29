// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::{
    PayrollRestState, RestError,
    access::{principal_from_headers, require_run_in_tx},
    lifecycle::audit_event,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use console_payroll_adapter_postgres::lifecycle::professional_release as review;
use console_platform_authz::{Action, Feature, authorize_org_wide};
use console_platform_db::with_audits;
use serde_json::{Value, json};
use uuid::Uuid;

pub const PATH: &str = "/api/v1/payroll/runs/{id}/professional-validation";

pub(crate) fn router() -> Router<PayrollRestState> {
    Router::new().route(PATH, get(read).post(record))
}

async fn read(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run): Path<Uuid>,
) -> Result<Json<Value>, RestError> {
    let p = principal_from_headers(&state, &headers).await?;
    authorize_org_wide(&p, Action::new(Feature::EvidenceAttach)).map_err(RestError::from_kernel)?;
    let (org, actor) = (p.org_id, p.user_id);
    with_audits(state.store.pool(), org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run).await?;
            let view = review::read(tx, run, *actor.as_uuid())
                .await
                .map_err(RestError::from_lifecycle)?;
            Ok((
                Json(view),
                vec![audit_event(
                    actor,
                    org,
                    "payroll_run.professional_validation.read",
                    "payroll_draft_run",
                    run,
                    None,
                )?],
            ))
        })
    })
    .await
}

async fn record(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run): Path<Uuid>,
    Json(input): Json<review::Review>,
) -> Result<Json<Uuid>, RestError> {
    let p = principal_from_headers(&state, &headers).await?;
    authorize_org_wide(&p, Action::new(Feature::EvidenceAttach)).map_err(RestError::from_kernel)?;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok());
    let (org, actor) = (p.org_id, p.user_id);
    with_audits(state.store.pool(), org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run).await?;
            let key = key.ok_or_else(|| {
                RestError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_idempotency_key",
                    "a UUID idempotency key is required",
                )
            })?;
            let action = match &input {
                review::Review::Propose { .. } => "PROPOSE",
                review::Review::Approve { .. } => "APPROVE",
                review::Review::Reject { .. } => "REJECT",
            };
            let (id, fresh) = review::apply(tx, *org.as_uuid(), *actor.as_uuid(), run, key, input)
                .await
                .map_err(RestError::from_lifecycle)?;
            let audit = if fresh {
                vec![audit_event(
                    actor,
                    org,
                    "payroll_run.professional_validation.record",
                    "payroll_draft_run",
                    run,
                    Some(json!({"receipt_id":id,"action":action})),
                )?]
            } else {
                Vec::new()
            };
            Ok((Json(id), audit))
        })
    })
    .await
}
