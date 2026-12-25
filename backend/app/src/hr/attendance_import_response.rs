// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{AttendanceEmployeeResolution, StoredAttendanceImportRow};

#[derive(Debug, Clone, Serialize)]
pub(super) struct AttendanceImportRowError {
    pub(super) source_sheet: String,
    pub(super) source_row: i32,
    pub(super) source_key: String,
    pub(super) code: String,
    pub(super) message: String,
    /// The number and the name as the file writes them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) employee_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) employee_name: Option<String>,
    /// Who the number found, when the name is somebody else's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) person: Option<Value>,
}

pub(super) fn attendance_row_error(
    row: &StoredAttendanceImportRow,
    code: impl Into<String>,
    message: impl Into<String>,
) -> AttendanceImportRowError {
    AttendanceImportRowError {
        source_sheet: row.source_sheet.clone(),
        source_row: row.source_row,
        source_key: row.source_key.clone(),
        code: code.into(),
        message: message.into(),
        employee_number: row.canonical.employee_number.clone(),
        employee_name: row.canonical.employee_name.clone(),
        person: None,
    }
}

pub(super) fn other_person_error(
    row: &StoredAttendanceImportRow,
    found: &AttendanceEmployeeResolution,
    (code, message): (&'static str, &'static str),
) -> AttendanceImportRowError {
    AttendanceImportRowError {
        person: Some(json!({"name": found.name, "employee_number": found.employee_number})),
        ..attendance_row_error(row, code, message)
    }
}

/// What the run keeps of an answer. Readers of the run list may not record attendance, and the run
/// outlives the people: the row errors stay without whom they name.
pub(super) fn kept_on_run(answer: &impl Serialize, errors: &str) -> Value {
    let mut kept = json!(answer);
    let rows = kept.get_mut(errors).and_then(Value::as_array_mut);
    for row in rows.into_iter().flatten().filter_map(Value::as_object_mut) {
        row.retain(|key, _| {
            !matches!(key.as_str(), "employee_number" | "employee_name" | "person")
        });
    }
    kept
}

#[derive(Debug, Serialize)]
pub(super) struct AttendanceImportSummaryItem {
    pub(super) run_id: Uuid,
    pub(super) status: String,
    pub(super) source_filename: String,
    pub(super) source_format: String,
    pub(super) source_sha256: String,
    pub(super) input_rows: i32,
    pub(super) candidate_rows: i32,
    pub(super) preserved_rows: i32,
    pub(super) dry_run_summary: Value,
    pub(super) apply_summary: Value,
    #[serde(with = "console_kernel_core::timestamp")]
    pub(super) created_at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(with = "console_kernel_core::timestamp::option")]
    pub(super) applied_at: Option<OffsetDateTime>,
}
