// SPDX-License-Identifier: LicenseRef-Proprietary
//! Suggestions from the shape of a column's values, never from its header: a
//! column the header names nothing for, whose sampled values all read as a
//! registration number with its check digit or as a mobile number, is
//! suggested as that field. It is a suggestion like any other: a person
//! confirms the sheet before a cell is kept.
//!
//! Dates are not suggested: a date column could be a hire, exit, birth or
//! contract date, and the values cannot tell which.

use std::collections::BTreeMap;

use super::classification::{
    allowed_restricted_target, is_dropped_employee_import_header, normalize_header_label,
};
use super::detect::{ColumnPlan, MappingSource, target_of};
use super::grid::GridSheet;
use super::roster_cells::import_phone;
use super::rrn::is_rrn_value;
use super::rrn_value::Rrn;

/// Data rows read below the header to judge a column.
pub const SHAPE_SAMPLE_ROWS: usize = 20;

/// The field every sampled value reads as, if there is exactly one.
#[must_use]
pub fn shape_target(values: &[String]) -> Option<&'static str> {
    if values.is_empty() {
        return None;
    }
    let registration = |v: &String| Rrn::parse(v).is_ok_and(|rrn| rrn.passes_mod11());
    let mobile = |v: &String| import_phone(v).is_some_and(|e164| e164.starts_with("+8210"));
    if values.iter().all(registration) {
        Some("rrn")
    } else if values.iter().all(mobile) {
        Some("phone")
    } else {
        None
    }
}

/// A cell the import would seal: a registration number's shape and birth date, and the check digit
/// of an alien or domestic residence number (seventh digit 5-8). Citizen numbers carry none since 2020.
#[must_use]
pub fn is_registration_number(text: &str) -> bool {
    Rrn::parse(text).is_ok_and(|rrn| !matches!(rrn.seventh_digit(), 5..=8) || rrn.passes_mod11())
}

/// A column the catalogue or memory gave an ordinary field never silently takes national IDs (a
/// registration number header, read as the business one, often holds foreigners' numbers). When
/// every value is one the import would seal, the registration number is offered in its place for a
/// person to confirm; otherwise the column is left for a person to map. Every data row is read: a
/// sample would miss the number further down.
pub fn withhold_id_columns(sheet: &GridSheet, header_row: u32, columns: &mut [ColumnPlan]) {
    for at in 0..columns.len() {
        let (column, label) = (
            columns[at].column,
            normalize_header_label(&columns[at].label),
        );
        let by_detection = matches!(
            columns[at].source,
            MappingSource::Catalog | MappingSource::Remembered
        );
        // The name anchors the header; a number in it is never read as a name, the staging guard drops it.
        if !by_detection
            || columns[at]
                .target
                .is_none_or(|target| matches!(target, "rrn" | "name"))
        {
            continue;
        }
        let values = || {
            (sheet.rows.iter())
                .filter(|row| row.index > header_row)
                .map(move |row| row.text(column))
                .filter(|text| !text.is_empty())
        };
        if !values().any(|text| is_rrn_value(&text)) {
            continue;
        }
        let offer = values().all(|text| is_registration_number(&text))
            && (!is_dropped_employee_import_header(&label)
                || allowed_restricted_target(&label) == Some("rrn"))
            && columns.iter().all(|other| other.target != Some("rrn"));
        columns[at].target = offer.then_some("rrn");
        columns[at].source = if offer {
            MappingSource::Values
        } else {
            MappingSource::Catalog
        };
    }
}

/// The field the catalogue maps a column's heading to, whatever the memory or a person said of the
/// column; `None` too for a column of registration numbers under another field's heading.
#[must_use]
pub fn catalogue_target(
    sheet: &GridSheet,
    header_row: u32,
    column: &ColumnPlan,
) -> Option<&'static str> {
    let (target, source) = target_of(&normalize_header_label(&column.label), &BTreeMap::new());
    let mut alone = [ColumnPlan {
        target,
        source,
        ..column.clone()
    }];
    withhold_id_columns(sheet, header_row, &mut alone);
    alone[0]
        .target
        .filter(|_| alone[0].source == MappingSource::Catalog)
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
    // A column with values but neither a header nor a suggestion stays listed
    // under its letter, mapped to nothing: the operator sees every column.
}

#[cfg(test)]
#[path = "detect_values_tests.rs"]
mod tests;
