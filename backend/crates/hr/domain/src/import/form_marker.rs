// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's marker sheet: what it records about the form a workbook was written from, and the roster
//! sheet it maps by field key while the header row still reads exactly as the marker recorded it.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use super::{
    FORM_ID, LISTS_SHEET, MARKER_SHEET, SPEC, SpecValue, Text, form_columns,
    form_target_for_header, guide_lines,
};
use crate::import::detect::{ColumnPlan, MappingSource, SheetDetection, known_target};
use crate::import::grid::{GridRow, GridSheet};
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

/// The heading that our form writes over why a row was left out: it is for the person who corrects
/// the row, and no field takes it.
#[must_use]
pub fn is_reason_heading(label: &str) -> bool {
    [&SPEC.reason.en, &SPEC.reason.ko]
        .into_iter()
        .any(|ours| ours == label.trim())
}

fn is_reserved_sheet(name: &str) -> bool {
    name == MARKER_SHEET || name == LISTS_SHEET
}

/// The row's first word, compared as a header is.
fn first_text(row: &GridRow) -> Option<String> {
    (row.cells.iter())
        .map(|(_, cell)| import_header_match_key(&cell.text()))
        .find(|text| !text.is_empty())
}

fn says(text: &Text, key: &str) -> bool {
    [&text.en, &text.ko]
        .iter()
        .any(|t| import_header_match_key(t) == key)
}

/// Whether the row is one of the example's made-up people, by name.
fn is_example_person(row: &GridRow) -> bool {
    let names = (SPEC.example.people.iter()).filter_map(|person| match person.get("name") {
        Some(SpecValue::Worded(name)) => Some(name),
        _ => None,
    });
    let cells: Vec<_> = (row.cells.iter())
        .map(|(_, cell)| import_header_match_key(&cell.text()))
        .collect();
    names
        .into_iter()
        .any(|name| cells.iter().any(|cell| says(name, cell)))
}

/// The rows the form itself writes on its guide and its example, their cells as [`line_key`]
/// reads them; the headings and the made-up people of the example are known by themselves.
/// shortcut: a line whose words changed since the form was downloaded is named as unread; keep
/// the former words beside the new ones if that is ever noise.
static OWN_LINES: LazyLock<BTreeSet<Vec<String>>> = LazyLock::new(|| {
    let mut lines = BTreeSet::new();
    for ko in [false, true] {
        for listed in [false, true] {
            let guide = guide_lines(ko, (0, 0), &|c| listed && c.options.is_empty());
            let written = guide.into_iter().filter(|line| !line.cells.is_empty());
            lines.extend(written.map(|line| line_key(line.cells)));
        }
        lines.insert(line_key([SPEC.example.title.get(ko).to_owned()]));
    }
    lines
});

/// A row's texts compared as headers are, its numbers aside: the limits the guide states are the
/// tenant's own.
fn line_key(cells: impl IntoIterator<Item = String>) -> Vec<String> {
    let text = |cell: String| {
        let mut key = import_header_match_key(&cell);
        key.retain(|c| !c.is_ascii_digit() && c != ',');
        key
    };
    let cells = cells.into_iter().filter(|cell| !cell.trim().is_empty());
    cells.map(text).collect()
}

fn is_own_line(row: &GridRow) -> bool {
    let texts = row.cells.iter().map(|(_, cell)| cell.text());
    is_example_person(row) || OWN_LINES.contains(&line_key(texts))
}

fn is_former_title(key: &str) -> bool {
    (SPEC.guide.formerly.iter()).any(|title| import_header_match_key(title) == key)
}

/// Whether the sheet is the guide of an earlier version: by its name and the title it opens with,
/// as a client's own sheet may well open with those words.
fn is_former_guide(sheet: &GridSheet) -> bool {
    let name = &SPEC.sheets.instructions;
    let title = sheet.rows.iter().find_map(first_text);
    [&name.en, &name.ko].contains(&&sheet.name) && title.is_some_and(|t| is_former_title(&t))
}

/// A row of such a guide: its title, or one cell that begins as one of its lines did.
fn is_former_line(row: &GridRow) -> bool {
    let mut texts = (row.cells.iter())
        .map(|(_, cell)| import_header_match_key(&cell.text()))
        .filter(|text| !text.is_empty());
    let (Some(text), None) = (texts.next(), texts.next()) else {
        return false;
    };
    let mut openings = SPEC.guide.former_lines.iter();
    is_former_title(&text) || openings.any(|line| text.starts_with(&import_header_match_key(line)))
}

/// Whether every heading of the row is one of the form's own labels.
fn is_own_heading(row: &GridRow) -> bool {
    let texts: Vec<_> = (row.cells.iter().map(|(_, cell)| cell.text()))
        .filter(|text| !text.trim().is_empty())
        .collect();
    texts.len() >= 3 && texts.iter().all(|t| form_target_for_header(t).is_some())
}

/// What stands on one of the form's own sheets that the form did not write: how many rows, and
/// the first of them (1-based).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unread {
    pub rows: usize,
    pub first: Option<u32>,
}

/// A sheet the form adds around its roster, skipped whether or not the marker still reads: by its
/// name, or by the title the guide and the example open with, which stays in the cells when a
/// person renames the sheet or another program saves the file without the marker. `Some` holds
/// what else stands on it, for the preview to say it stays out; `None` is a sheet to read. The
/// roster's own sheet is read whatever was pasted into it.
#[must_use]
pub fn own_sheet(marker: Option<&FormMarker>, sheet: &GridSheet) -> Option<Unread> {
    if is_reserved_sheet(&sheet.name) {
        return Some(Unread::default());
    }
    let names = &SPEC.sheets;
    if marker.is_some_and(|m| m.roster == sheet.name)
        || [&names.roster.en, &names.roster.ko].contains(&&sheet.name)
    {
        return None;
    }
    let title = sheet.rows.iter().find_map(first_text);
    let opens_with = |text: &Text| title.as_ref().is_some_and(|title| says(text, title));
    let example = opens_with(&SPEC.example.title)
        || marker.is_some_and(|m| m.is_form_sheet(&sheet.name))
            && [&names.example.en, &names.example.ko].contains(&&sheet.name);
    let former = is_former_guide(sheet);
    // A guide that lost its title was pasted over: what is on it is read.
    if !example && !former && !opens_with(&SPEC.guide.title) {
        return None;
    }
    let ours = |row: &GridRow| is_own_line(row) || is_own_heading(row);
    let mut unread = (sheet.rows.iter())
        .filter(|row| !(row.is_blank() || ours(row) || former && is_former_line(row)));
    let first = unread.next().map(|row| row.index + 1);
    Some(Unread {
        rows: usize::from(first.is_some()) + unread.count(),
        first,
    })
}

/// The sheet without the rows the form wrote on it, for one read because of what else is on it.
/// Its headings stay: people may stand under them.
#[must_use]
pub fn without_own_lines(sheet: &GridSheet) -> GridSheet {
    let mut sheet = sheet.clone();
    let former = is_former_guide(&sheet);
    (sheet.rows).retain(|row| !(is_own_line(row) || former && is_former_line(row)));
    sheet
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
            if at == 0 && key == REASON_KEY && is_reason_heading(&label) {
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
