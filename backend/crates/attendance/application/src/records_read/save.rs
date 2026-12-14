// SPDX-License-Identifier: LicenseRef-Proprietary
//! The save preview, the receipt and the conflicts a save reports.

use serde::Serialize;
use time::Date;
use uuid::Uuid;

use super::{DayRead, EntryRead, MarkCounts, iso_date};

#[derive(Debug, Clone, Serialize)]
pub struct CellPreview {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    /// Effective employer policy, resolved by the server for this cell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_span_minutes: Option<u32>,
    /// OK · UNCHANGED · REFUSED · CONFLICT.
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<DayRead>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SavePreview {
    pub cells: Vec<CellPreview>,
    pub ok: i64,
    pub unchanged: i64,
    pub refused: i64,
    pub conflicts: i64,
    /// Marks the save would clear and open, by tone.
    pub closes: MarkCounts,
    pub opens: MarkCounts,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveReceipt {
    pub batch_id: Uuid,
    pub saved: i64,
    pub unchanged: i64,
    pub closes: MarkCounts,
    pub opens: MarkCounts,
    /// The saved days the server changed: a split past the limit or a break added.
    pub adjusted: Vec<SaveAdjustment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SaveAdjustment {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub split_minutes: u32,
    pub break_added_minutes: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Conflict {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub base_entry_id: Option<Uuid>,
    pub current: Option<EntryRead>,
    pub mine: String,
}
