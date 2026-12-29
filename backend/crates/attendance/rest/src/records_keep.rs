// SPDX-License-Identifier: LicenseRef-Proprietary
//! HR keeps the record of a day beside what was clocked after its close.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use console_attendance_application::records::KeepInput;
use serde_json::json;

use crate::schedule::{Body, WRITE, caller};
use crate::{AttendanceRestState, RestError, principal};

/// The right to correct a record is the right to decide that it stays.
pub(super) async fn keep(
    State(s): State<AttendanceRestState>,
    h: HeaderMap,
    Body(b): Body<KeepInput>,
) -> Result<Json<serde_json::Value>, RestError> {
    let c = caller(&principal(&s, &h).await?, WRITE)?;
    let days = s
        .store
        .keep_records(&c, b)
        .await
        .map_err(RestError::schedule)?;
    Ok(Json(json!({ "days": days })))
}
