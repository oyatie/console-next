// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a mapped sheet's columns are called in its raw rows and in the preview.

use std::collections::BTreeSet;

use console_hr_domain::import::classification::{
    employee_import_column_classification, normalize_header_label,
};
use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::grid::{GridSheet, column_letter};

use crate::import::types::EmployeeImportColumn;

/// The raw-row key of each column: its normalised label, made unique.
pub(super) fn keys(columns: &[ColumnPlan]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    columns
        .iter()
        .map(|c| {
            let label = normalize_header_label(&c.label);
            let key = if label.is_empty() || seen.contains(&label) {
                format!("{label}@{}", column_letter(c.column))
            } else {
                label
            };
            seen.insert(key.clone());
            key
        })
        .collect()
}

pub(super) fn column(plan: &ColumnPlan, key: &str, sheet: &GridSheet) -> EmployeeImportColumn {
    let classification = employee_import_column_classification(key, plan.target);
    EmployeeImportColumn {
        source_header: plan.label.trim().to_owned(),
        normalized_header: key.to_owned(),
        column: Some(column_letter(plan.column)),
        hidden: sheet.hidden_columns.binary_search(&plan.column).is_ok(),
        target: plan.target.map(ToOwned::to_owned),
        preview_allowed: classification == "canonical" || classification == "retained",
        classification: classification.to_owned(),
        notice: None,
    }
}
