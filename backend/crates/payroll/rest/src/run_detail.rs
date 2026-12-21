// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_payroll_adapter_postgres::{
    PayrollRunDetail, RunDetailFilter, get_run_in_tx, get_run_with_filter_in_tx,
};
use console_platform_db::with_audited_snapshot;
use uuid::Uuid;

use crate::{PayrollRestState, RestError, access, principal_from_headers};

#[derive(Debug, serde::Deserialize)]
pub(crate) struct RunDetailParams {
    limit: Option<i64>,
    offset: Option<i64>,
    missing_bank_only: Option<bool>,
    attention_only: Option<bool>,
    q: Option<String>,
    legal_entity_id: Option<Uuid>,
    workplace_id: Option<Uuid>,
}

pub(crate) async fn get_run(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(params): Query<RunDetailParams>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;

    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let missing_bank_only = params.missing_bank_only.unwrap_or(false);
    let attention_only = params.attention_only.unwrap_or(false);
    let q = params.q;
    let detail =
        with_audited_snapshot::<_, Option<PayrollRunDetail>, RestError>(&pool, org, move |tx| {
            Box::pin(async move {
                let access = access::register_access(tx, org, actor).await?;
                let group =
                    console_payroll_adapter_postgres::pay_groups::run_pay_group_in_tx(tx, run_id)
                        .await
                        .map_err(RestError::from_store)?;
                if group.is_none_or(|group| group.is_some_and(|id| !access.groups.contains(&id))) {
                    return Ok((None, Vec::new()));
                }
                let filter = RunDetailFilter {
                    scope: access.scope.as_ref(),
                    missing_bank_only,
                    attention_only,
                    q: q.as_deref(),
                    legal_entity_id: params.legal_entity_id,
                    workplace_id: params.workplace_id,
                };
                let detail =
                    get_run_with_filter_in_tx(tx, run_id, params.limit, params.offset, &filter)
                        .await
                        .map_err(RestError::from_store)?;
                let events = if detail.is_some() {
                    vec![
                        AuditEvent::new(
                            Some(actor),
                            AuditAction::new("payroll_run.read").map_err(RestError::from_kernel)?,
                            "payroll_draft_run",
                            run_id.to_string(),
                            TraceContext::generate(),
                            time::OffsetDateTime::now_utc(),
                        )
                        .with_org(org),
                    ]
                } else {
                    Vec::new()
                };
                Ok((detail, events))
            })
        })
        .await?;

    let detail = detail
        .ok_or_else(|| RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found"))?;
    Ok(Json(detail).into_response())
}

pub(super) async fn run_detail_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    run_id: Uuid,
) -> Result<PayrollRunDetail, RestError> {
    get_run_in_tx(tx, run_id, None, None)
        .await
        .map_err(RestError::from_store)?
        .ok_or_else(|| RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found"))
}

#[cfg(test)]
mod tests {
    use super::RunDetailParams;
    use axum::extract::Query;
    use axum::http::Uri;

    #[test]
    fn run_detail_params_accept_attention_only_flag() {
        let uri: Uri = "/api/v1/payroll/runs/00000000-0000-0000-0000-000000000001?limit=50&offset=50&attention_only=true"
            .parse()
            .expect("valid uri");
        let Query(params) = Query::<RunDetailParams>::try_from_uri(&uri).expect("valid query");
        assert_eq!(params.limit, Some(50));
        assert_eq!(params.offset, Some(50));
        assert_eq!(params.attention_only, Some(true));
        assert_eq!(params.missing_bank_only, None);
    }

    #[test]
    fn run_detail_params_default_attention_only_to_none() {
        let uri: Uri = "/api/v1/payroll/runs/00000000-0000-0000-0000-000000000001?missing_bank_only=true&q=Kim"
            .parse()
            .expect("valid uri");
        let Query(params) = Query::<RunDetailParams>::try_from_uri(&uri).expect("valid query");
        assert_eq!(params.missing_bank_only, Some(true));
        assert_eq!(params.attention_only, None);
        assert_eq!(params.q.as_deref(), Some("Kim"));
    }
}
