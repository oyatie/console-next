// SPDX-License-Identifier: LicenseRef-Proprietary
//! The legal entity and workplace a roster names once, above its header: a
//! cell whose text the catalogue reads as the company or the workplace
//! header, and the value further right on the same row. Every row of the
//! sheet then belongs there unless it names its own.

use super::classification::{employee_import_target_for_header, normalize_header_label};
use super::grid::{GridSheet, cell_ref};

/// A label found above the header: its cell, and its value with that value's
/// cell (`None` when nothing is written beside it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Labelled {
    pub label_cell: String,
    pub value: Option<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilePlace {
    pub company: Option<Labelled>,
    pub workplace: Option<Labelled>,
}

/// The place the rows above `header_row` (0-based) name; the first label of
/// each kind wins.
#[must_use]
pub fn file_place(sheet: &GridSheet, header_row: u32) -> FilePlace {
    let target = |text: &str| employee_import_target_for_header(&normalize_header_label(text));
    let mut place = FilePlace::default();
    for row in sheet.rows.iter().filter(|r| r.index < header_row) {
        for (at, (column, cell)) in row.cells.iter().enumerate() {
            let slot = match target(&cell.text()) {
                Some("company") => &mut place.company,
                Some("workplace") => &mut place.workplace,
                _ => continue,
            };
            if slot.is_some() {
                continue;
            }
            // A blank value ends at the next label: that label is not this one's value.
            let value = row.cells[at + 1..]
                .iter()
                .map(|(c, cell)| (cell.text(), *c))
                .take_while(|(text, _)| !matches!(target(text), Some("company" | "workplace")))
                .find(|(text, _)| !text.is_empty())
                .map(|(text, c)| (text, cell_ref(c, row.index)));
            *slot = Some(Labelled {
                label_cell: cell_ref(*column, row.index),
                value,
            });
        }
    }
    place
}

#[cfg(test)]
#[path = "file_place_tests.rs"]
mod tests;
