// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a write of records answers: its receipt, or a refusal that names the rows.
use axum::Json;
use axum::http::StatusCode;
use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_application::records_read::SaveReceipt;
use serde_json::json;

use crate::RestError;

/// A refusal that carries its rows (409 `entry_conflict`, 422 `cells_refused`)
/// under `error.details`, the one place the console's `ApiError` keeps them.
pub(crate) fn refused(e: ScheduleStoreError) -> RestError {
    let (status, code, message, details) = match e {
        ScheduleStoreError::EntryConflict(conflicts) => (
            StatusCode::CONFLICT,
            "entry_conflict",
            "someone saved these days after you read them",
            json!({ "conflicts": conflicts }),
        ),
        ScheduleStoreError::CellsRefused(refused) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "cells_refused",
            "cells that cannot be saved were sent; nothing was saved",
            json!({ "refused": refused }),
        ),
        other => return RestError::schedule(other),
    };
    let mut error = RestError::new(status, code, message);
    error.details = Some(details);
    error
}

pub(super) type Written = Result<(StatusCode, Json<SaveReceipt>), RestError>;

pub(super) fn written((v, fresh): (SaveReceipt, bool)) -> (StatusCode, Json<SaveReceipt>) {
    (
        if fresh {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(v),
    )
}
