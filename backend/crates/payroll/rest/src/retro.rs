// SPDX-License-Identifier: LicenseRef-Proprietary
//! Retroactive pay and provisional-rate settlement adjustment endpoints:
//! `GET/POST /api/v1/payroll/runs/{id}/retro-adjustments`.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use console_payroll_adapter_postgres::retro::{
    CreateRetroAdjustmentInput, RetroAdjustmentRow, create_retro_adjustment_in_tx,
    list_retro_adjustments_in_tx,
};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::access::{require_pay_action_in_tx, require_run_in_tx, visible_pay_groups};
use crate::lifecycle::audit_event;
use crate::{PayrollRestState, RestError, principal_from_headers};

pub const PAYROLL_RUN_RETRO_ADJUSTMENTS_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/retro-adjustments";

#[derive(Debug, Serialize)]
struct RetroAdjustmentListResponse {
    run_id: Uuid,
    items: Vec<RetroAdjustmentRow>,
    total: usize,
}

pub(crate) fn router() -> Router<PayrollRestState> {
    Router::new().route(
        PAYROLL_RUN_RETRO_ADJUSTMENTS_PATH_TEMPLATE,
        get(list_retro_adjustments).post(create_retro_adjustment),
    )
}

fn require_retro_toggle(state: &PayrollRestState) -> Result<(), RestError> {
    if !state.is_released("payroll-retro") {
        return Err(RestError::new(
            StatusCode::FORBIDDEN,
            "feature_not_released",
            "retroactive pay adjustments are not released yet",
        ));
    }
    Ok(())
}

async fn list_retro_adjustments(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
) -> Result<Json<RetroAdjustmentListResponse>, RestError> {
    require_retro_toggle(&state)?;
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let items = with_audits::<_, Vec<RetroAdjustmentRow>, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            let read = Feature::PayrollRunRead;
            require_run_in_tx(tx, org, actor, read, run_id).await?;
            let facts = require_pay_action_in_tx(tx, org, actor, read).await?;
            let groups = visible_pay_groups(tx, &facts, read).await?;
            let items = list_retro_adjustments_in_tx(tx, run_id, &groups)
                .await
                .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.retro_adjustments.read",
                "payroll_draft_run",
                run_id,
                Some(json!({ "count": items.len() })),
            )?;
            Ok((items, vec![event]))
        })
    })
    .await?;
    let total = items.len();
    Ok(Json(RetroAdjustmentListResponse {
        run_id,
        items,
        total,
    }))
}

async fn create_retro_adjustment(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Json(body): Json<CreateRetroAdjustmentInput>,
) -> Result<(StatusCode, Json<RetroAdjustmentRow>), RestError> {
    require_retro_toggle(&state)?;
    let principal = principal_from_headers(&state, &headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let created = with_audits::<_, RetroAdjustmentRow, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let row =
                create_retro_adjustment_in_tx(tx, *org.as_uuid(), run_id, *actor.as_uuid(), body)
                    .await
                    .map_err(RestError::from_lifecycle)?;
            let action = if row.withdraws_adjustment_id.is_some() {
                "payroll_run.retro_adjustment.withdraw"
            } else {
                "payroll_run.retro_adjustment.create"
            };
            let event = audit_event(
                actor,
                org,
                action,
                "payroll_retro_adjustment",
                row.id,
                Some(json!({
                    "run_id": run_id,
                    "employee_id": row.employee_id,
                    "adjustment_kind": row.adjustment_kind,
                    "source_period": row.source_period,
                    "total_gross_delta_won": row.total_gross_delta_won,
                    "withdraws_adjustment_id": row.withdraws_adjustment_id,
                    "source_run_id": row.source_run_id,
                })),
            )?;
            Ok((row, vec![event]))
        })
    })
    .await?;
    Ok((StatusCode::CREATED, Json(created)))
}
