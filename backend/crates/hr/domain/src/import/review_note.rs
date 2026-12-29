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

impl Note {
    /// The id of the note's item: its cell, for two cells of one row may both not read.
    pub(super) fn item_id(&self) -> String {
        let id = format!("sheet:{}#{}", self.sheet, self.reason);
        match (self.row, &self.cell) {
            (Some(_), Some(cell)) => format!("{id}@{cell}"),
            (Some(row), None) => format!("{id}@{row}"),
            (None, _) => id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Note;

    #[test]
    fn two_unreadable_cells_of_one_row_are_two_items() {
        let id = |row, cell: Option<&str>| {
            let cell = cell.map(str::to_owned);
            let (reason, sheet) = ("fact_invalid", "Roster".to_owned());
            Note {
                reason,
                blocking: false,
                sheet,
                row,
                cell,
                rows: 1,
            }
            .item_id()
        };
        assert_eq!(id(Some(4), Some("F4")), "sheet:Roster#fact_invalid@F4");
        assert_eq!(id(Some(4), Some("G4")), "sheet:Roster#fact_invalid@G4");
        assert_eq!(id(Some(4), None), "sheet:Roster#fact_invalid@4");
        assert_eq!(id(None, Some("D1")), "sheet:Roster#fact_invalid");
    }
}
