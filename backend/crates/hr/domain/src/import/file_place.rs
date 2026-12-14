//! The legal entity and workplace a roster names once, above its header: a
//! cell whose text the catalogue reads as the company or the workplace
//! header, and the value further right on the same row. Every row of the
//! sheet then belongs there unless it names its own.

use super::grid::GridSheet;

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
pub fn file_place(_sheet: &GridSheet, _header_row: u32) -> FilePlace {
    FilePlace::default()
}

#[cfg(test)]
#[path = "file_place_tests.rs"]
mod tests;
