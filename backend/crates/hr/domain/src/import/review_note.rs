// SPDX-License-Identifier: LicenseRef-Proprietary
//! A parse note the review queue lists.

/// A sheet-level item (`sheet_needs_mapping`, `rrn_unavailable`) or a cell
/// the parse could not keep (`rrn_invalid`). `rows`: the rows it covers, `row` the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub reason: &'static str,
    pub blocking: bool,
    pub sheet: String,
    pub row: Option<i32>,
    pub cell: Option<String>,
    pub rows: usize,
}
