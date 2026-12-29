// SPDX-License-Identifier: LicenseRef-Proprietary
//! An emergency contact staged beside the run, never kept in its rows.

use console_hr_domain::import::grid::GridRow;

use crate::import::sheet_canonical::Targets;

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
