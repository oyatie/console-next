// SPDX-License-Identifier: LicenseRef-Proprietary
//! Suggestions from the shape of a column's values, never from its header: a
//! column the header names nothing for, whose sampled values all read as a
//! registration number with its check digit or as a mobile number, is
//! suggested as that field. It is a suggestion like any other: a person
//! confirms the sheet before a cell is kept.
//!
//! Dates are not suggested: a date column could be a hire, exit, birth or
//! contract date, and the values cannot tell which.

use super::classification::{is_dropped_employee_import_header, normalize_header_label};
use super::detect::{ColumnPlan, MappingSource};
use super::grid::GridSheet;
use super::roster_cells::import_phone;
use super::rrn_value::Rrn;

/// Data rows read below the header to judge a column.
pub const SHAPE_SAMPLE_ROWS: usize = 20;

/// The field every sampled value reads as, if there is exactly one.
#[must_use]
pub fn shape_target(values: &[String]) -> Option<&'static str> {
    if values.is_empty() {
        return None;
    }
    let registration =
        |v: &String| Rrn::parse(&v.replace(' ', "")).is_ok_and(|rrn| rrn.passes_mod11());
    let mobile = |v: &String| import_phone(v).is_some_and(|e164| e164.starts_with("+8210"));
    if values.iter().all(registration) {
        Some("rrn")
    } else if values.iter().all(mobile) {
        Some("phone")
    } else {
        None
    }
}

/// Fills the unmapped columns of a detected header from their values. A
/// remembered exclusion, a restricted header and a target another column
/// already has are left as they are.
pub fn suggest_from_values(sheet: &GridSheet, header_row: u32, columns: &mut Vec<ColumnPlan>) {
    let data: Vec<_> = sheet
        .rows
        .iter()
        .filter(|row| row.index > header_row && !row.is_blank())
        .take(SHAPE_SAMPLE_ROWS)
        .collect();
    let mut unlabeled: Vec<u32> = data
        .iter()
        .flat_map(|row| row.cells.iter().map(|(c, _)| *c))
        .filter(|c| !columns.iter().any(|plan| plan.column == *c))
        .collect();
    unlabeled.sort_unstable();
    unlabeled.dedup();
    columns.extend(unlabeled.into_iter().map(|column| ColumnPlan {
        column,
        label: String::new(),
        target: None,
        source: MappingSource::Catalog,
    }));
    columns.sort_by_key(|plan| plan.column);
    for at in 0..columns.len() {
        let plan = &columns[at];
        let excluded = plan.source == MappingSource::Remembered
            || plan.source == MappingSource::Operator
            || is_dropped_employee_import_header(&normalize_header_label(&plan.label));
        if plan.target.is_some() || excluded {
            continue;
        }
        let values: Vec<String> = data
            .iter()
            .map(|row| row.text(plan.column))
            .filter(|text| !text.is_empty())
            .collect();
        let Some(target) = shape_target(&values) else {
            continue;
        };
        if columns.iter().all(|other| other.target != Some(target)) {
            columns[at].target = Some(target);
            columns[at].source = MappingSource::Values;
        }
    }
    // A column with neither a header nor a suggestion is no column at all.
    columns.retain(|plan| !plan.label.is_empty() || plan.target.is_some());
}

#[cfg(test)]
#[path = "detect_values_tests.rs"]
mod tests;
