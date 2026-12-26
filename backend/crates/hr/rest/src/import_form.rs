// SPDX-License-Identifier: LicenseRef-Proprietary
//! The standardized employee import form, behind the import's org-wide management gate:
//! its description (what the web spreadsheet draws) and the workbook written from it. The
//! general form, which names no company, is anyone's.

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::import::form_book::{
    EmployeeImportForm, form_filename, general_form_workbook, write_form, write_form_with_reason,
};
use console_platform_authz::Principal;
use console_platform_request_context::error_i18n::prefers_korean;

use crate::HrApiError;

pub const IMPORT_FORM_PATH: &str = "/api/v1/employees/import/form";
pub const IMPORT_FORM_WORKBOOK_PATH: &str = "/api/v1/employees/import/form/workbook";
/// Served without a sign-in: a client prepares the file before anyone there has an account.
pub const IMPORT_FORM_GENERAL_PATH: &str = "/api/v1/employees/import/form/general";
pub const IMPORT_FORM_ROUTE_PATHS: &[&str] = &[
    IMPORT_FORM_PATH,
    IMPORT_FORM_WORKBOOK_PATH,
    IMPORT_FORM_GENERAL_PATH,
];

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

pub fn router(hr: HrService) -> Router {
    Router::new()
        .route(IMPORT_FORM_PATH, get(form))
        .route(IMPORT_FORM_WORKBOOK_PATH, get(workbook))
        .with_state(hr)
}

async fn form(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    headers: HeaderMap,
) -> Result<Json<EmployeeImportForm>, HrApiError> {
    let ko = prefers_korean(&headers);
    Ok(Json(hr.employee_import_form(&principal, ko).await?))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkbookQuery {
    #[serde(default)]
    reason: bool,
}

async fn workbook(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<WorkbookQuery>,
    headers: HeaderMap,
) -> Result<Response, HrApiError> {
    let form = hr
        .employee_import_form(&principal, prefers_korean(&headers))
        .await?;
    let bytes = if query.reason {
        write_form_with_reason(&form)?
    } else {
        write_form(&form)?
    };
    Ok(download(&form.filename, bytes))
}

/// The same writer as [`workbook`], so the form clients are given is always this release's.
pub async fn general(headers: HeaderMap) -> Result<Response, HrApiError> {
    let ko = prefers_korean(&headers);
    Ok(download(form_filename(ko), general_form_workbook(ko)?))
}

fn download(filename: &str, bytes: impl Into<Body>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static(XLSX)),
        (header::CONTENT_DISPOSITION, attachment(filename)),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
    ];
    (headers, bytes.into()).into_response()
}

/// RFC 6266 with an RFC 5987 `filename*`, so a Korean name survives; the plain
/// `filename` is the ASCII fallback for clients that read only that.
fn attachment(name: &str) -> HeaderValue {
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b".-_".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    HeaderValue::from_str(&format!(
        "attachment; filename=\"employee-import-form.xlsx\"; filename*=UTF-8''{encoded}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

#[cfg(test)]
mod tests {
    use super::attachment;

    #[test]
    fn a_non_ascii_file_name_is_percent_encoded_with_an_ascii_fallback() {
        let name = "caf\u{e9} form.xlsx";
        assert_eq!(
            attachment(name).to_str().unwrap_or_default(),
            "attachment; filename=\"employee-import-form.xlsx\"; \
             filename*=UTF-8''caf%C3%A9%20form.xlsx"
        );
    }
}
