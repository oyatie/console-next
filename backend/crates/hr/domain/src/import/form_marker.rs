// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's marker sheet: what it records about the form a workbook was written from, and the roster
//! sheet it maps by field key while the header row still reads exactly as the marker recorded it.

use super::{FORM_ID, LISTS_SHEET, MARKER_SHEET, SPEC, form_columns, form_target_for_header};
use crate::import::detect::{ColumnPlan, MappingSource, SheetDetection, known_target};
use crate::import::grid::GridSheet;
use crate::import::pii::import_header_match_key;

/// What a workbook's marker sheet says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormMarker {
    pub version: u32,
    pub roster: String,
    /// The sheets the form adds around the roster (instructions, example, lists, marker).
    pub sheets: Vec<String>,
    /// `(field key, header as written)` in column order.
    pub columns: Vec<(String, String)>,
}

/// The marker's key for the reason column, which fills no field.
const REASON_KEY: &str = "import_reason";

/// The marker sheet's rows for a form written in `ko` or English.
#[must_use]
pub fn marker_rows(ko: bool) -> Vec<Vec<String>> {
    let s = &SPEC.sheets;
    let mut rows = vec![
        vec![FORM_ID.to_owned(), SPEC.version.to_string()],
        vec!["roster".to_owned(), s.roster.get(ko).to_owned()],
        vec![
            "sheets".to_owned(),
            s.instructions.get(ko).to_owned(),
            s.example.get(ko).to_owned(),
            LISTS_SHEET.to_owned(),
            MARKER_SHEET.to_owned(),
        ],
    ];
    rows.extend(
        form_columns(ko)
            .into_iter()
            .map(|c| vec!["column".to_owned(), c.key.to_owned(), c.header]),
    );
    rows
}

/// [`marker_rows`] for a form that opens with the reason column.
#[must_use]
pub fn marker_rows_with_reason(ko: bool) -> Vec<Vec<String>> {
    let mut rows = marker_rows(ko);
    let header = SPEC.reason.get(ko).to_owned();
    let columns = rows.iter().position(|row| row[0] == "column");
    let reason = vec!["column".to_owned(), REASON_KEY.to_owned(), header];
    rows.insert(columns.unwrap_or(rows.len()), reason);
    rows
}

fn is_reserved_sheet(name: &str) -> bool {
    name == MARKER_SHEET || name == LISTS_SHEET
}

/// A sheet the form adds around its roster, skipped whether or not the marker still reads: by its
/// reserved name, or by the title the guide and the example open with. That title stays in the
/// cells when a person renames the sheet or another program saves the file without the marker.
#[must_use]
pub fn is_our_own_sheet(sheet: &GridSheet) -> bool {
    let first = (sheet.rows.iter().flat_map(|row| &row.cells))
        .map(|(_, cell)| import_header_match_key(&cell.text()))
        .find(|text| !text.is_empty());
    let titles = [&SPEC.guide.title, &SPEC.example.title];
    is_reserved_sheet(&sheet.name)
        || first.is_some_and(|first| {
            (titles.iter().flat_map(|t| [&t.en, &t.ko]))
                .any(|title| import_header_match_key(title) == first)
        })
}

/// The workbook's marker, if it has one that reads.
#[must_use]
pub fn read_marker(sheets: &[GridSheet]) -> Option<FormMarker> {
    let sheet = sheets.iter().find(|s| s.name == MARKER_SHEET)?;
    let mut rows = sheet.rows.iter();
    let head = rows.next()?;
    if head.text(0) != FORM_ID {
        return None;
    }
    let version = head.text(1).parse().ok()?;
    let (mut roster, mut extra, mut columns) = (None, Vec::new(), Vec::new());
    for row in rows {
        let rest = || row.cells.iter().skip(1).map(|(_, c)| c.text());
        match row.text(0).as_str() {
            "roster" => roster = Some(row.text(1)),
            "sheets" => extra = rest().collect(),
            "column" => columns.push((row.text(1), row.text(2))),
            _ => return None,
        }
    }
    let roster = roster.filter(|r| !r.is_empty())?;
    (!columns.is_empty()).then_some(FormMarker {
        version,
        roster,
        sheets: extra,
        columns,
    })
}

impl FormMarker {
    /// A sheet the form added around the roster, never a roster itself.
    #[must_use]
    pub fn is_form_sheet(&self, name: &str) -> bool {
        // Only the form's own guide and example: an edited marker never hides another sheet.
        let ours = [&SPEC.sheets.instructions, &SPEC.sheets.example];
        is_reserved_sheet(name)
            || (name != self.roster
                && ours.iter().any(|s| s.en == name || s.ko == name)
                && self.sheets.iter().any(|s| s == name))
    }

    /// The roster sheet mapped by the marker, or `None` (another sheet, or a
    /// header row that no longer reads exactly as the marker recorded it).
    #[must_use]
    pub fn detect(&self, sheet: &GridSheet) -> Option<SheetDetection> {
        if sheet.name != self.roster {
            return None;
        }
        let header = sheet.rows.first().filter(|row| row.index == 0)?;
        if header.cells.len() != self.columns.len() {
            return None;
        }
        let mut columns: Vec<ColumnPlan> = Vec::new();
        for (at, (key, written)) in self.columns.iter().enumerate() {
            let column = u32::try_from(at).ok()?;
            let label = header.text(column);
            // Why a row was left out is for the person correcting it: no field takes it.
            if at == 0 && key == REASON_KEY && [&SPEC.reason.en, &SPEC.reason.ko].contains(&&label)
            {
                columns.push(ColumnPlan {
                    column,
                    label,
                    target: None,
                    source: MappingSource::Form,
                });
                continue;
            }
            let target = known_target(key)?;
            // The header must be what our form writes for that key: an edited marker
            // never maps a header to another field.
            if label != written.trim()
                || form_target_for_header(&label) != Some(target)
                || columns.iter().any(|c| c.target == Some(target))
            {
                return None;
            }
            columns.push(ColumnPlan {
                column,
                label,
                target: Some(target),
                source: MappingSource::Form,
            });
        }
        Some(SheetDetection::Mapped {
            header_row: 0,
            columns,
        })
    }
}

#[cfg(test)]
#[path = "form_marker_tests.rs"]
mod tests;
