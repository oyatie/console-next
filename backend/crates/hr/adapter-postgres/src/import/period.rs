// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days and hours worked are facts of one pay period: what a run without a
//! period does with them.
use console_hr_domain::import::classification::employee_import_target_for_header;
use console_hr_domain::import::review::Note;
use serde_json::Value;
use std::collections::BTreeSet;

use crate::import::parsed::ParsedEmployeeImportWorkbook;
use crate::import::workbook::left_out;

/// The targets that are facts of one pay period.
pub const PERIOD_TARGETS: [&str; 5] = [
    "work_days",
    "regular_hours",
    "overtime_hours",
    "night_hours",
    "holiday_hours",
];

/// A run without a pay period has no reader for a period's days and hours:
/// they are left out of every row, typed value and stored cell alike, and one
/// non-blocking note says so. Their headings are named among those left out, with no
/// field to import them as. Nobody chose that, so the memory keeps what it reads them as,
/// except where a person chose a field for the heading in another column or sheet.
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
            *slot = None;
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
    let mut sheet = None;
    for report in parsed.sheets.iter_mut().chain(&mut parsed.shown) {
        let name = report["name"].as_str().map(ToOwned::to_owned);
        for column in report["columns"].as_array_mut().into_iter().flatten() {
            // The page sends a column shown as left out back as left out: its heading still says what it holds.
            let target = column["target"].as_str().or_else(|| {
                employee_import_target_for_header(column["label"].as_str().unwrap_or_default())
            });
            if target.is_some_and(|t| PERIOD_TARGETS.contains(&t)) {
                if column["filled"].as_u64() > Some(0) {
                    sheet = sheet.or_else(|| name.clone());
                }
                column["target"] = Value::Null;
            }
        }
    }
    for report in &mut parsed.shown {
        name_left_out(report);
    }
    let chosen: BTreeSet<String> = (parsed.remembered.iter())
        .filter(|(_, target)| target.is_some())
        .map(|(key, _)| key.clone())
        .collect();
    for (key, target) in &mut parsed.remembered {
        if target.is_none() && !chosen.contains(key) {
            *target = parsed.period_headings.get(key).cloned();
        }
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

/// The headings left out of a shown sheet once its days and hours are.
fn name_left_out(report: &mut Value) {
    let known = report["left_out"].take();
    let mut left = left_out(&report["columns"]);
    for column in &mut left {
        let known = (known.as_array().into_iter().flatten())
            .find(|k| k["column"] == column["column"])
            .and_then(|k| k["catalogue_target"].as_str());
        if let Some(field) = known.filter(|f| !PERIOD_TARGETS.contains(f)) {
            column["catalogue_target"] = field.into();
        }
    }
    if left.is_empty() {
        report.as_object_mut().map(|r| r.remove("left_out"));
    } else {
        report["left_out"] = left.into();
    }
}
