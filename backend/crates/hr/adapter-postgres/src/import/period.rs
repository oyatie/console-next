// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days and hours worked are facts of one pay period: what a run without a
//! period does with them.
use console_hr_domain::import::review::Note;
use serde_json::Value;

use crate::import::parsed::ParsedEmployeeImportWorkbook;

/// The targets that are facts of one pay period.
pub const PERIOD_TARGETS: [&str; 5] = [
    "work_days",
    "regular_hours",
    "overtime_hours",
    "night_hours",
    "holiday_hours",
];

/// A stored sheet's columns as a run without a pay period imported them.
#[must_use]
pub fn without_period(columns: &Value) -> Value {
    let mut columns = columns.clone();
    for column in columns.as_array_mut().into_iter().flatten() {
        let target = column["target"].as_str();
        if target.is_some_and(|t| PERIOD_TARGETS.contains(&t)) {
            column["target"] = Value::Null;
        }
    }
    columns
}

/// A run without a pay period has no reader for a period's days and hours:
/// they are left out of every row, typed value and stored cell alike, and one
/// non-blocking note says so. Each sheet's report keeps the field that a column
/// was read as: a sheet is confirmed as it was reported, so a field missing
/// there would come back, and be remembered, as a column left out on purpose.
pub fn drop_period_values(parsed: &mut ParsedEmployeeImportWorkbook) {
    let headers: Vec<String> = parsed
        .columns
        .iter()
        .filter(|c| {
            c.target
                .as_deref()
                .is_some_and(|t| PERIOD_TARGETS.contains(&t))
        })
        .map(|c| c.normalized_header.clone())
        .collect();
    let mut sheet = None;
    for row in &mut parsed.rows {
        if let Some(cells) = row.raw_row.as_object_mut() {
            for header in &headers {
                cells.remove(header);
            }
        }
        let Some(typed) = &mut row.canonical else {
            continue;
        };
        for slot in [
            &mut typed.work_days,
            &mut typed.regular_hours,
            &mut typed.overtime_hours,
            &mut typed.night_hours,
            &mut typed.holiday_hours,
        ] {
            if slot.take().is_some() && sheet.is_none() {
                sheet = Some(row.source_sheet.clone());
            }
        }
    }
    // The preview says the same: these columns are not imported, not stored.
    for column in parsed.columns.iter_mut().filter(|c| {
        c.target
            .as_deref()
            .is_some_and(|t| PERIOD_TARGETS.contains(&t))
    }) {
        column.target = None;
        column.classification = "restricted".to_owned();
        column.preview_allowed = false;
    }
    if let Some(sheet) = sheet {
        parsed.notes.push(Note {
            reason: "work_period_missing",
            blocking: false,
            sheet,
            row: None,
            cell: None,
            rows: 1,
        });
    }
}
