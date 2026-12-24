// SPDX-License-Identifier: LicenseRef-Proprietary
//! Punch CSV/XLSX batch import route: `POST /api/v1/attendance/batches/import`.

use std::collections::HashMap;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use console_attendance_application::punch_import::{
    LongSpanConfirmationKey, ParsedPunchRow, PunchBatchImportReceipt,
};
use serde::Deserialize;

use crate::punch_parse::{MAX_IMPORT_BYTES, MAX_IMPORT_ROWS, parse_punch_bytes};
use crate::schedule::{Body, WRITE, caller};
use crate::{AttendanceRestState, RestError, audit, idempotency, principal};
use console_platform_excel::{WorkbookReadError, guard::codes as excel_codes};

pub const BATCH_IMPORT_PATH: &str = "/api/v1/attendance/batches/import";

pub const MAX_IMPORT_BASE64_BYTES: usize = MAX_IMPORT_BYTES.div_ceil(3) * 4;
pub const MAX_IMPORT_JSON_HEADROOM_BYTES: usize = 1024 * 1024;
pub const MAX_IMPORT_BODY_BYTES: usize = MAX_IMPORT_BASE64_BYTES + MAX_IMPORT_JSON_HEADROOM_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PunchParseError {
    pub(crate) status: StatusCode,
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl PunchParseError {
    pub(crate) fn new(status: StatusCode, code: &'static str, msg: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: msg.into(),
        }
    }
    pub(crate) fn validation(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "validation", msg)
    }
    pub(crate) fn too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "uploaded file exceeds 8 MiB limit",
        )
    }
    pub(crate) fn from_workbook(err: WorkbookReadError) -> Self {
        if err.code() == excel_codes::FILE_TOO_LARGE {
            Self::too_large()
        } else {
            Self::new(StatusCode::UNPROCESSABLE_ENTITY, err.code(), err.message())
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PunchBatchImportBody {
    filename: String,
    #[serde(default)]
    content_base64: Option<String>,
    #[serde(default)]
    csv_text: Option<String>,
    #[serde(default)]
    evidence_note: Option<String>,
    #[serde(default)]
    dry_run: bool,
    #[serde(default)]
    confirmed_long_spans: Vec<LongSpanConfirmationKey>,
}

enum RawUpload {
    Base64(String),
    CsvText(String),
}

pub(crate) fn router() -> Router<AttendanceRestState> {
    Router::new().route(BATCH_IMPORT_PATH, post(import_punch_batch))
}

/// Mounts the punch-import route behind its dedicated 8 MiB (base64 + JSON headroom)
/// request-context body limit so regular attendance routes stay capped at 2 MiB.
pub(crate) fn mounted_router(state: AttendanceRestState) -> Router {
    let verifier = state.jwt.clone();
    let pool = state.store.pool().clone();
    let r = router()
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            audit::read_refusal,
        ))
        .with_state(state);
    console_platform_request_context::with_request_context_body_limit(
        r,
        verifier,
        pool,
        MAX_IMPORT_BODY_BYTES,
    )
}

fn map_parse_error(err: PunchParseError) -> RestError {
    RestError::new(err.status, err.code, err.message)
}

const MAX_EVIDENCE_NOTE_CHARS: usize = 500;

fn validate_evidence_note(filename: &str, note: Option<&str>) -> Result<(), RestError> {
    let Some(trimmed) = note.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let combined_len = filename.chars().count() + 3 + trimmed.chars().count();
    if combined_len > MAX_EVIDENCE_NOTE_CHARS {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            format!(
                "evidence_note combined with filename must not exceed {MAX_EVIDENCE_NOTE_CHARS} characters"
            ),
        ));
    }
    Ok(())
}

async fn import_punch_batch(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Body(body): Body<PunchBatchImportBody>,
) -> Result<(StatusCode, Json<PunchBatchImportReceipt>), RestError> {
    let p = principal(&state, &headers).await?;
    let c = caller(&p, WRITE)?;
    let filename = body.filename.trim().to_owned();
    if filename.is_empty() || filename.chars().count() > 200 {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "filename must be between 1 and 200 characters",
        ));
    }
    validate_evidence_note(&filename, body.evidence_note.as_deref())?;
    if body.confirmed_long_spans.len() > MAX_IMPORT_ROWS {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            format!("confirmed_long_spans exceeds maximum {MAX_IMPORT_ROWS} items"),
        ));
    }
    let upload = match (body.content_base64, body.csv_text) {
        (Some(b64), None) => {
            if b64.trim().len() > MAX_IMPORT_BASE64_BYTES {
                return Err(map_parse_error(PunchParseError::too_large()));
            }
            RawUpload::Base64(b64)
        }
        (None, Some(text)) => {
            if text.len() > MAX_IMPORT_BYTES {
                return Err(map_parse_error(PunchParseError::too_large()));
            }
            RawUpload::CsvText(text)
        }
        _ => {
            return Err(RestError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation",
                "supply exactly one of content_base64 or csv_text",
            ));
        }
    };

    let key = if body.dry_run {
        headers
            .get("idempotency-key")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("attendance-punch-dry-run-preview")
            .to_owned()
    } else {
        idempotency(&headers)?
    };

    let parse_filename = filename.clone();
    let (rows, parse_errors, unread_columns) = tokio::task::spawn_blocking(move || {
        let bytes = match upload {
            RawUpload::Base64(b64) => STANDARD.decode(b64.trim()).map_err(|_| {
                PunchParseError::validation("content_base64 must be valid standard base64")
            })?,
            RawUpload::CsvText(text) => text.into_bytes(),
        };
        parse_punch_bytes(&parse_filename, &bytes)
    })
    .await
    .map_err(|_| {
        RestError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "punch file parser failed",
        )
    })?
    .map_err(map_parse_error)?;

    let written: HashMap<usize, (Option<String>, Option<String>)> = rows
        .iter()
        .map(|r| {
            let who = (r.employee_number.clone(), r.employee_name.clone());
            (r.row_number, who)
        })
        .collect();
    let by_number_alone = |r: &&ParsedPunchRow| {
        r.employee_id.is_none() && r.employee_number.is_some() && r.employee_name.is_none()
    };
    let unnamed_rows = rows.iter().filter(by_number_alone).count();
    let mut confirmed_long_spans = body.confirmed_long_spans;
    confirmed_long_spans.sort();
    confirmed_long_spans.dedup();

    let (mut receipt, fresh) = state
        .store
        .import_punch_batch(
            &c,
            &key,
            filename,
            body.evidence_note,
            body.dry_run,
            rows,
            parse_errors,
            confirmed_long_spans,
        )
        .await
        .map_err(RestError::schedule)?;
    audit::read(
        &state,
        &p,
        "attendance.punch_import_read",
        "query".to_owned(),
        &receipt.subjects,
        None,
    )
    .await?;
    receipt.unread_columns = unread_columns;
    receipt.unnamed_rows = unnamed_rows;
    for error in &mut receipt.errors {
        if let Some((number, name)) = written.get(&error.row_number) {
            error.employee_number.clone_from(number);
            error.employee_name.clone_from(name);
        }
    }

    let status = if fresh {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(receipt)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use serde_json::json;
    use time::macros::date;
    use uuid::Uuid;

    #[test]
    fn upload_limit_constants_align_to_8_mib() {
        assert_eq!(MAX_IMPORT_BYTES, 8_388_608);
        assert_eq!(MAX_IMPORT_BASE64_BYTES, 11_184_812);
        assert_eq!(MAX_IMPORT_BODY_BYTES, 12_233_388);
    }

    #[test]
    fn import_body_deserializes_explicit_long_span_confirmations() {
        let emp = Uuid::new_v4();
        let body: PunchBatchImportBody = serde_json::from_value(json!({
            "filename": "punches.csv",
            "csv_text": "employee_number,work_date,clock_in\nE-1,2026-10-15,09:00\n",
            "dry_run": false,
            "confirmed_long_spans": [{ "employee_id": emp, "work_date": "2026-10-15" }]
        }))
        .unwrap();
        assert_eq!(
            body.confirmed_long_spans,
            vec![LongSpanConfirmationKey {
                employee_id: emp,
                work_date: date!(2026 - 10 - 15),
            }]
        );
    }

    #[test]
    fn evidence_note_validator_rejects_overlong_combined_notes_with_422() {
        assert!(validate_evidence_note("punches.csv", None).is_ok());
        assert!(validate_evidence_note("punches.csv", Some("   ")).is_ok());
        let max_note = "a".repeat(MAX_EVIDENCE_NOTE_CHARS - "punches.csv".len() - 3);
        assert!(validate_evidence_note("punches.csv", Some(&max_note)).is_ok());

        let too_long = format!("{max_note}x");
        let err = validate_evidence_note("punches.csv", Some(&too_long)).unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err.code, "validation");
    }
}
