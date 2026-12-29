// SPDX-License-Identifier: LicenseRef-Proprietary
//! The legal entity and workplace a sheet labels once above its header,
//! given to every row whose own column does not say (a mapped company or
//! workplace column wins). A label with nothing beside it holds the file: the
//! sheet says where its people belong and does not say it.

use std::collections::BTreeMap;

use console_hr_domain::import::file_place::{Labelled, file_place};
use console_hr_domain::import::grid::GridSheet;
use console_hr_domain::import::review::Note;
use console_hr_domain::import::rrn::is_rrn_value;

/// `(text, cell)` of each value the rows take from the label block.
#[derive(Default)]
pub(super) struct SheetPlace {
    pub company: Option<(String, String)>,
    pub workplace: Option<(String, String)>,
}

impl SheetPlace {
    /// The block above `header_row` (0-based) for the targets no column maps;
    /// a blank value is a blocking note naming the label's cell.
    pub(super) fn read(
        sheet: &GridSheet,
        header_row: u32,
        (company_mapped, workplace_mapped): (bool, bool),
        notes: &mut Vec<Note>,
    ) -> Self {
        let found = file_place(sheet, header_row);
        let mut take = |labelled: Option<Labelled>, mapped: bool, reason: &'static str| {
            let labelled = labelled.filter(|_| !mapped)?;
            // A national ID beside the label is never read as the place: it would be staged with every row.
            let value = labelled.value.filter(|(text, _)| !is_rrn_value(text));
            if value.is_none() {
                notes.push(Note {
                    reason,
                    blocking: true,
                    sheet: sheet.name.clone(),
                    row: None,
                    cell: Some(labelled.label_cell),
                    rows: 1,
                });
            }
            value
        };
        Self {
            company: take(found.company, company_mapped, "file_company_missing"),
            workplace: take(found.workplace, workplace_mapped, "file_workplace_missing"),
        }
    }

    /// The value cells the rows take, under their targets.
    pub(super) fn cells(&self, cells: &mut BTreeMap<&str, String>) {
        for (target, value) in [("company", &self.company), ("workplace", &self.workplace)] {
            if let Some((_, cell)) = value {
                cells.insert(target, cell.clone());
            }
        }
    }
}

#[cfg(test)]
#[path = "roster_label_block_sheet.rs"]
mod roster_label_block_sheet;

#[cfg(test)]
#[path = "roster_label_block_tests.rs"]
mod roster_label_block_tests;
