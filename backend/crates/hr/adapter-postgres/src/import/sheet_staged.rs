// SPDX-License-Identifier: LicenseRef-Proprietary
//! Cells whose values are staged beside the run, never kept in its rows.

use console_hr_domain::import::facts::read_staged;
use console_hr_domain::import::grid::GridRow;

use crate::import::sheet_canonical::Targets;

/// A staged fact cell in the form the record keeps: an address through the register's
/// own address check.
pub(super) fn staged_value(target: &str, text: &str) -> Option<String> {
    let value = read_staged(target, text)?;
    let value = if target == "address" {
        let checked =
            crate::register_facts::normalize("address", &serde_json::Value::String(value))
                .ok()??;
        crate::import::fact_catalogs::canonical_address(&checked)?
    } else {
        value
    };
    // The stage's own bound (data_import_row_facts.value).
    (value.chars().count() <= 2000).then_some(value)
}

/// An emergency contact in three columns (name, relation, phone), read as its one cell.
pub(super) fn contact_columns(targets: &Targets<'_>, row: &GridRow) -> Option<(u32, String)> {
    let (name, phone) = (
        targets.text(row, "emergency_contact_name"),
        targets.text(row, "emergency_contact_phone"),
    );
    let column = (targets.column("emergency_contact_name"))
        .or_else(|| targets.column("emergency_contact_phone"))?;
    (name.is_some() || phone.is_some()).then(|| {
        let relation = targets
            .text(row, "emergency_contact_relation")
            .unwrap_or_default();
        (
            column,
            format!(
                "{}/{relation}/{}",
                name.unwrap_or_default(),
                phone.unwrap_or_default()
            ),
        )
    })
}
