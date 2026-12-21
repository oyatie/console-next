// SPDX-License-Identifier: LicenseRef-Proprietary
//! Own readiness admission and data share the canonical facts transaction.
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use console_kernel_core::{KernelError, OrgId, UserId};
use console_payroll_adapter_postgres::annual::annual_withholding_in_tx;
use console_payroll_adapter_postgres::{MyPayrollLinePage, list_my_lines_in_tx};
use console_platform_authz::cedar_pbac::visible::load_facts;

use crate::{PayrollRestState, RestError, principal_from_headers};
use serde::Deserialize;

pub(super) fn router() -> Router<PayrollRestState> {
    Router::new()
        .route(crate::PAYROLL_MY_PAYSLIPS_PATH, get(list_my_lines))
        .route(crate::PAYROLL_MY_ANNUAL_PATH, get(annual))
}

#[derive(Debug, Deserialize)]
pub(crate) struct PageParams {
    pub(crate) limit: Option<i64>,
    pub(crate) offset: Option<i64>,
}

async fn list_my_lines(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let page = console_platform_db::with_org_conn::<_, _, RestError>(
        state.store.pool(),
        principal.org_id,
        move |tx| {
            Box::pin(async move {
                let Some(employee) = own_employee(tx, principal.org_id, principal.user_id).await?
                else {
                    return Ok(MyPayrollLinePage {
                        items: Vec::new(),
                        total: 0,
                        limit: params.limit.unwrap_or(100),
                        offset: params.offset.unwrap_or(0),
                    });
                };
                list_my_lines_in_tx(tx, employee, params.limit, params.offset)
                    .await
                    .map_err(RestError::from_store)
            })
        },
    )
    .await?;
    Ok(Json(page).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnnualParams {
    year: i32,
}

async fn annual(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Query(params): Query<AnnualParams>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    if principal.support.is_some() {
        return Err(RestError::from_kernel(KernelError::forbidden(
            "an employee session is required",
        )));
    }
    let summary = console_platform_db::with_org_snapshot::<_, _, RestError>(
        state.store.pool(),
        principal.org_id,
        move |tx| {
            Box::pin(async move {
                let employee = own_employee(tx, principal.org_id, principal.user_id)
                    .await?
                    .ok_or_else(|| {
                        RestError::from_kernel(KernelError::forbidden("no linked employee"))
                    })?;
                annual_withholding_in_tx(
                    tx,
                    principal.org_id,
                    principal.user_id,
                    employee,
                    params.year,
                )
                .await
                .map_err(RestError::from_store)
            })
        },
    )
    .await?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        Json(summary),
    )
        .into_response())
}

async fn own_employee(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<Option<uuid::Uuid>, RestError> {
    let facts = load_facts(tx, org, *actor.as_uuid())
        .await
        .map_err(RestError::from_kernel)?;
    let Some(employee) = facts.linked_employee_id() else {
        return Ok(None);
    };
    let allowed = facts
        .authorize_employee_self_read(employee)
        .map_err(|error| {
            tracing::error!(%error, "employee self-read Cedar decision failed");
            RestError::unavailable("employee self-read decision is unavailable")
        })?;
    if !allowed {
        return Err(RestError::from_kernel(KernelError::forbidden(
            "employee self-read requires the caller's own record",
        )));
    }
    Ok(Some(employee))
}
