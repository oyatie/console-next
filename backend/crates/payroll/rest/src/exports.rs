// SPDX-License-Identifier: LicenseRef-Proprietary
//! Statutory wage ledger and generic bank transfer export endpoints
//! (zero GL export; gated behind `payroll-exports`, explicit purpose required,
//! audited with subject IDs, row count, and SHA-256 payload digest).

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use console_payroll_adapter_postgres::exports::{
    load_bank_transfer_batch_in_tx, load_wage_ledger_in_tx, record_bank_transfer_file_in_tx,
    sha256_hex,
};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::access::{require_pay_export_in_tx, require_run_in_tx};
use crate::exports_format::{bank_transfer_csv, wage_ledger_csv, wage_ledger_xlsx};
use crate::lifecycle::audit_event;
use crate::{PayrollRestState, RestError, principal_from_headers};

pub const PAYROLL_RUN_WAGE_LEDGER_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/wage-ledger";
pub const PAYROLL_RUN_BANK_TRANSFER_EXPORT_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/bank-transfer-export";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportQuery {
    format: Option<String>,
    export_purpose: Option<String>,
}

struct ExportPayload {
    bytes: Vec<u8>,
    content_type: &'static str,
    filename: Option<String>,
}

pub(crate) fn router() -> Router<PayrollRestState> {
    Router::new()
        .route(PAYROLL_RUN_WAGE_LEDGER_PATH_TEMPLATE, get(wage_ledger))
        .route(
            PAYROLL_RUN_BANK_TRANSFER_EXPORT_PATH_TEMPLATE,
            get(bank_transfer_export),
        )
}

fn require_exports_toggle(state: &PayrollRestState) -> Result<(), RestError> {
    if !state.is_released("payroll-exports") {
        return Err(RestError::new(
            StatusCode::FORBIDDEN,
            "feature_not_released",
            "payroll exports are not released yet",
        ));
    }
    Ok(())
}

/// Requires an explicit non-empty purpose on every export format (no default).
fn parse_purpose(raw: Option<String>) -> Result<String, RestError> {
    let trimmed = raw.unwrap_or_default().trim().to_owned();
    if trimmed.is_empty() {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "export_purpose_required",
            "export_purpose is required for payroll exports",
        ));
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

fn build_response(payload: ExportPayload) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(payload.content_type));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    if let Some(filename) = payload.filename {
        let disp = format!("attachment; filename=\"{filename}\"");
        if let Ok(value) = HeaderValue::from_str(&disp) {
            headers.insert(CONTENT_DISPOSITION, value);
        }
    }
    (StatusCode::OK, headers, payload.bytes).into_response()
}

async fn wage_ledger(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, RestError> {
    require_exports_toggle(&state)?;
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
    let purpose = parse_purpose(query.export_purpose)?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let payload = with_audits::<_, ExportPayload, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
            require_pay_export_in_tx(tx, org, actor).await?;
            let report = load_wage_ledger_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let period = report
                .attribution_month
                .as_deref()
                .unwrap_or(&report.period_end);
            let payload = match format.as_str() {
                "csv" => ExportPayload {
                    bytes: wage_ledger_csv(&report),
                    content_type: "text/csv; charset=utf-8",
                    filename: Some(format!("wage-ledger-{period}.csv")),
                },
                "xlsx" => {
                    let bytes = wage_ledger_xlsx(&report).map_err(|msg| {
                        RestError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", msg)
                    })?;
                    ExportPayload {
                        bytes,
                        content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                        filename: Some(format!("wage-ledger-{period}.xlsx")),
                    }
                }
                _ => ExportPayload {
                    bytes: serde_json::to_vec(&report).map_err(|err| {
                        RestError::new(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "internal",
                            format!("failed to serialize wage ledger: {err}"),
                        )
                    })?,
                    content_type: "application/json",
                    filename: None,
                },
            };
            let subject_employee_ids: Vec<Uuid> =
                report.rows.iter().filter_map(|r| r.employee_id).collect();
            // Lines without a linked employee are still people in the file.
            let subject_line_ids: Vec<Uuid> = report.rows.iter().map(|r| r.line_id).collect();
            let payload_sha256 = sha256_hex(&payload.bytes);
            let event = audit_event(
                actor,
                org,
                "payroll_run.wage_ledger.export",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "format": format,
                    "export_purpose": purpose,
                    "row_count": report.employee_count,
                    "employee_count": report.employee_count,
                    "subject_employee_ids": subject_employee_ids,
                    "subject_line_ids": subject_line_ids,
                    "payload_sha256": payload_sha256,
                })),
            )?;
            Ok((payload, vec![event]))
        })
    })
    .await?;

    Ok(build_response(payload))
}

async fn bank_transfer_export(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Path(run_id): Path<Uuid>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, RestError> {
    require_exports_toggle(&state)?;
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
    let purpose = parse_purpose(query.export_purpose)?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    let payload = with_audits::<_, ExportPayload, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            require_pay_export_in_tx(tx, org, actor).await?;
            let batch = load_bank_transfer_batch_in_tx(tx, run_id)
                .await
                .map_err(RestError::from_lifecycle)?;
            let payload = if format == "csv" {
                // The CSV is the file that goes to the bank: its submission attests this file.
                record_bank_transfer_file_in_tx(tx, &batch)
                    .await
                    .map_err(RestError::from_lifecycle)?;
                ExportPayload {
                    bytes: bank_transfer_csv(&batch),
                    content_type: "text/csv; charset=utf-8",
                    filename: Some(format!(
                        "{}.csv",
                        batch.batch_reference.to_ascii_lowercase()
                    )),
                }
            } else {
                ExportPayload {
                    bytes: serde_json::to_vec(&batch).map_err(|err| {
                        RestError::new(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "internal",
                            format!("failed to serialize bank transfer batch: {err}"),
                        )
                    })?,
                    content_type: "application/json",
                    filename: None,
                }
            };
            // The JSON batch also names the excluded people; the CSV holds transfers only.
            let excluded = (format != "csv").then_some(&batch.excluded);
            let subject_employee_ids: Vec<Uuid> = batch
                .items
                .iter()
                .filter_map(|i| i.employee_id)
                .chain(excluded.into_iter().flatten().filter_map(|e| e.employee_id))
                .collect();
            let subject_line_ids: Vec<Uuid> = batch
                .items
                .iter()
                .map(|i| i.line_id)
                .chain(excluded.into_iter().flatten().map(|e| e.line_id))
                .collect();
            let payload_sha256 = sha256_hex(&payload.bytes);
            let event = audit_event(
                actor,
                org,
                "payroll_run.bank_transfer.export",
                "payroll_draft_run",
                run_id,
                Some(json!({
                    "format": format,
                    "export_purpose": purpose,
                    "row_count": batch.transfer_count,
                    "transfer_count": batch.transfer_count,
                    "excluded_count": batch.excluded_count,
                    "total_transfer_won": batch.total_transfer_won,
                    "subject_employee_ids": subject_employee_ids,
                    "subject_line_ids": subject_line_ids,
                    "payload_sha256": payload_sha256,
                })),
            )?;
            Ok((payload, vec![event]))
        })
    })
    .await?;

    Ok(build_response(payload))
}

#[cfg(test)]
mod tests {
    use super::parse_purpose;
    use axum::http::StatusCode;

    #[test]
    fn explicit_export_purpose_is_required_without_default() {
        let missing = parse_purpose(None).unwrap_err();
        assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(missing.code, "export_purpose_required");

        let blank = parse_purpose(Some("   ".into())).unwrap_err();
        assert_eq!(blank.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(blank.code, "export_purpose_required");

        assert_eq!(
            parse_purpose(Some(" labor audit ".into())).unwrap(),
            "labor audit"
        );
    }
}
