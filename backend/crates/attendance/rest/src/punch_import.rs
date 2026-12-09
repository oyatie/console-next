// SPDX-License-Identifier: LicenseRef-Proprietary
//! Punch CSV/XLSX batch import route: `POST /api/v1/attendance/batches/import`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use console_attendance_application::punch_import::PunchBatchImportReceipt;
use serde::Deserialize;

use crate::punch_parse::{MAX_IMPORT_BYTES, parse_punch_bytes};
use crate::schedule::{Body, WRITE, caller};
use crate::{AttendanceRestState, RestError, idempotency, principal};

pub const BATCH_IMPORT_PATH: &str = "/api/v1/attendance/batches/import";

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
}

pub(crate) fn router() -> Router<AttendanceRestState> {
    Router::new().route(BATCH_IMPORT_PATH, post(import_punch_batch))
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
    let bytes = match (body.content_base64, body.csv_text) {
        (Some(b64), None) => {
            if b64.len() > MAX_IMPORT_BYTES * 2 {
                return Err(RestError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation",
                    "encoded file exceeds maximum upload size",
                ));
            }
            STANDARD.decode(b64.trim()).map_err(|_| {
                RestError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation",
                    "content_base64 must be valid standard base64",
                )
            })?
        }
        (None, Some(text)) => text.into_bytes(),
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

    let (rows, parse_errors) = parse_punch_bytes(&filename, &bytes)
        .map_err(|msg| RestError::new(StatusCode::UNPROCESSABLE_ENTITY, "validation", msg))?;

    let (receipt, fresh) = state
        .store
        .import_punch_batch(
            &c,
            &key,
            filename,
            body.evidence_note,
            body.dry_run,
            rows,
            parse_errors,
        )
        .await
        .map_err(RestError::schedule)?;

    let status = if fresh {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(receipt)))
}
