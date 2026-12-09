// SPDX-License-Identifier: LicenseRef-Proprietary
//! Statutory and accounting export endpoints for a payroll run:
//! - `GET /api/v1/payroll/runs/{id}/wage-ledger` (LSA Art. 48 wage ledger)
//! - `GET /api/v1/payroll/runs/{id}/bank-transfer-export`
//! - `GET /api/v1/payroll/runs/{id}/gl-journal-export`

use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use console_payroll_adapter_postgres::exports::{
    BankTransferBatch, PayrollGlJournalReport, WageLedgerReport, load_bank_transfer_batch_in_tx,
    load_gl_journal_in_tx, load_wage_ledger_in_tx,
};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::access::require_run_in_tx;
use crate::exports_format::{bank_transfer_csv, gl_journal_csv, wage_ledger_csv, wage_ledger_xlsx};
use crate::lifecycle::audit_event;
use crate::{PayrollRestState, RestError, principal_from_headers};

pub const PAYROLL_RUN_WAGE_LEDGER_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/wage-ledger";
pub const PAYROLL_RUN_BANK_TRANSFER_EXPORT_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/bank-transfer-export";
pub const PAYROLL_RUN_GL_JOURNAL_EXPORT_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/gl-journal-export";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportQuery {
    format: Option<String>,
    export_purpose: Option<String>,
}

pub(crate) fn router() -> Router<PayrollRestState> {
    Router::new()
        .route(PAYROLL_RUN_WAGE_LEDGER_PATH_TEMPLATE, get(wage_ledger))
        .route(
            PAYROLL_RUN_BANK_TRANSFER_EXPORT_PATH_TEMPLATE,
            get(bank_transfer_export),
        )
        .route(
            PAYROLL_RUN_GL_JOURNAL_EXPORT_PATH_TEMPLATE,
            get(gl_journal_export),
        )
}

fn parse_purpose(raw: Option<String>, require_explicit: bool) -> Result<String, RestError> {
    let trimmed = raw.unwrap_or_default().trim().to_owned();
    if trimmed.is_empty() {
        if require_explicit {
            return Err(RestError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "export_purpose_required",
                "export_purpose is required when downloading payroll export files",
            ));
        }
        return Ok("statutory_review".to_owned());
    }
    if trimmed.chars().count() > 200 {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "export_purpose must be at most 200 characters",
        ));
    }
    Ok(trimmed)
}

fn file_response(bytes: Vec<u8>, content_type: &'static str, filename: String) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    let disp = format!("attachment; filename=\"{filename}\"");
    if let Ok(value) = HeaderValue::from_str(&disp) {
        headers.insert(CONTENT_DISPOSITION, value);
    }
    (StatusCode::OK, headers, bytes).into_response()
}

async fn wage_ledger(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let format = query
        .format
        .as_deref()
        .unwrap_or("json")
        .trim()
        .to_ascii_lowercase();
    if !matches!(format.as_str(), "json" | "csv" | "xlsx") {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "format must be json, csv, or xlsx",
        ));
    }
    let purpose = parse_purpose(query.export_purpose, format != "json")?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let format_audit = format.clone();
    let report = with_audits::<_, WageLedgerReport, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
            let report = load_wage_ledger_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.wage_ledger.export",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "format": format_audit,
                    "export_purpose": purpose,
                    "employee_count": report.employee_count,
                })),
            )?;
            Ok((report, vec![event]))
        })
    })
    .await?;

    let period = report
        .attribution_month
        .as_deref()
        .unwrap_or(&report.period_end);
    match format.as_str() {
        "csv" => Ok(file_response(
            wage_ledger_csv(&report),
            "text/csv; charset=utf-8",
            format!("wage-ledger-{period}.csv"),
        )),
        "xlsx" => {
            let bytes = wage_ledger_xlsx(&report).map_err(|msg| {
                RestError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", msg)
            })?;
            Ok(file_response(
                bytes,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                format!("wage-ledger-{period}.xlsx"),
            ))
        }
        _ => Ok(Json(report).into_response()),
    }
}

async fn bank_transfer_export(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let format = query
        .format
        .as_deref()
        .unwrap_or("json")
        .trim()
        .to_ascii_lowercase();
    if !matches!(format.as_str(), "json" | "csv") {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "format must be json or csv",
        ));
    }
    let purpose = parse_purpose(query.export_purpose, format != "json")?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let format_audit = format.clone();
    let batch = with_audits::<_, BankTransferBatch, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let batch = load_bank_transfer_batch_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.bank_transfer.export",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "format": format_audit,
                    "export_purpose": purpose,
                    "transfer_count": batch.transfer_count,
                    "excluded_count": batch.excluded_count,
                    "total_transfer_won": batch.total_transfer_won,
                })),
            )?;
            Ok((batch, vec![event]))
        })
    })
    .await?;

    if format == "csv" {
        Ok(file_response(
            bank_transfer_csv(&batch),
            "text/csv; charset=utf-8",
            format!("{}.csv", batch.batch_reference.to_ascii_lowercase()),
        ))
    } else {
        Ok(Json(batch).into_response())
    }
}

async fn gl_journal_export(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let format = query
        .format
        .as_deref()
        .unwrap_or("json")
        .trim()
        .to_ascii_lowercase();
    if !matches!(format.as_str(), "json" | "csv") {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "format must be json or csv",
        ));
    }
    let purpose = parse_purpose(query.export_purpose, format != "json")?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let format_audit = format.clone();
    let report = with_audits::<_, PayrollGlJournalReport, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
            let report = load_gl_journal_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let event = audit_event(
                actor,
                org,
                "payroll_run.gl_journal.export",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "format": format_audit,
                    "export_purpose": purpose,
                    "total_debit_won": report.total_debit_won,
                    "total_credit_won": report.total_credit_won,
                    "balanced": report.balanced,
                })),
            )?;
            Ok((report, vec![event]))
        })
    })
    .await?;

    let period = report
        .attribution_month
        .as_deref()
        .unwrap_or(&report.period_end);
    if format == "csv" {
        Ok(file_response(
            gl_journal_csv(&report),
            "text/csv; charset=utf-8",
            format!("gl-journal-{period}.csv"),
        ))
    } else {
        Ok(Json(report).into_response())
    }
}
