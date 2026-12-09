// SPDX-License-Identifier: LicenseRef-Proprietary
//! Contracts for device/CSV/XLSX punch batch import (`POST /api/v1/attendance/batches/import`).

use serde::{Deserialize, Serialize};
use time::Date;
use uuid::Uuid;

use crate::records_read::MarkCounts;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

/// One parsed punch row resolved to KST integer minutes (`0..=2880`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedPunchRow {
    pub row_number: usize,
    pub employee_id: Option<Uuid>,
    pub employee_number: Option<String>,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub clock_in_minutes: u16,
    pub clock_out_minutes: Option<u16>,
}

/// Row-level parse or resolution error reported cleanly without partial writes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PunchImportRowError {
    pub row_number: usize,
    pub code: String,
    pub message: String,
}

/// Result of previewing (`dry_run: true`) or persisting a punch device import batch.
#[derive(Debug, Clone, Serialize)]
pub struct PunchBatchImportReceipt {
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<Uuid>,
    pub filename: String,
    pub source: &'static str,
    pub evidence_kind: &'static str,
    pub parsed_rows: usize,
    pub imported_cells: i64,
    pub unchanged_cells: i64,
    pub error_count: usize,
    pub errors: Vec<PunchImportRowError>,
    pub closes: MarkCounts,
    pub opens: MarkCounts,
}
