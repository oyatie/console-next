// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's own guide and example beside a roster: skipped, but never people who were typed on
//! one of them without a word.
#![allow(clippy::unwrap_used)]
use serde_json::json;

use super::*;
use console_hr_domain::import::form::{
    MARKER_SHEET, example_rows, form_columns, form_spec, marker_rows,
};
use console_hr_domain::import::grid::{Cell, GridRow, cell_ref};
use uuid::Uuid;

pub(super) fn sheet(name: &str, rows: &[Vec<String>]) -> GridSheet {
    let cells = |row: &Vec<String>| {
        (0..)
            .zip(row)
            .filter(|(_, text)| !text.is_empty())
            .map(|(c, text)| (c, Cell::Text(text.clone())))
            .collect()
    };
    GridSheet {
        hidden_columns: Vec::new(),
        name: name.into(),
        rows: (0..)
            .zip(rows)
            .map(|(index, row)| GridRow {
                index,
                cells: cells(row),
            })
            .collect(),
    }
}

pub(super) fn read(sheets: &[GridSheet], mapping: Value) -> ParsedEmployeeImportWorkbook {
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: None,
    };
    let mapping: WorkbookMappingRequest = serde_json::from_value(mapping).unwrap();
    parse_workbook(&ctx, sheets, &BTreeMap::new(), &mapping).unwrap()
}

fn header() -> Vec<String> {
    form_columns(false).into_iter().map(|c| c.header).collect()
}

fn person(name: &str) -> Vec<String> {
    let cell = |key: &str| match key {
        "name" => name.to_owned(),
        "hire_date" => "2024-03-04".to_owned(),
        _ => String::new(),
    };
    form_columns(false).iter().map(|c| cell(c.key)).collect()
}

/// The example as the form writes it with `people` typed below it.
fn example(people: &[&str]) -> Vec<Vec<String>> {
    let mut rows = vec![vec![form_spec().example.title.en.clone()], header()];
    rows.extend(example_rows(false));
    rows.extend(people.iter().map(|name| person(name)));
    rows
}

/// `(name, status, source, rows)` of each sheet the preview lists.
pub(super) fn listed(
    parsed: &ParsedEmployeeImportWorkbook,
) -> Vec<(&str, &str, Option<&str>, u64)> {
    (parsed.shown.iter())
        .map(|s| {
            let text = |key: &str| s[key].as_str();
            (
                text("name").unwrap(),
                text("status").unwrap(),
                text("source"),
                s["rows"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn form(roster: &[Vec<String>], example_sheet: &[Vec<String>]) -> [GridSheet; 3] {
    [
        sheet("Employees", roster),
        sheet("Example", example_sheet),
        sheet("console_form", &marker_rows(false)),
    ]
}

#[test]
fn people_typed_on_the_example_sheet_are_listed_and_can_be_read() {
    let empty = [header()];
    let untouched = read(&form(&empty, &example(&[])), json!({}));
    assert_eq!(listed(&untouched), [("Employees", "mapped", None, 0)]);
    assert!(untouched.notes.is_empty());

    let sheets = form(&empty, &example(&["Kim One", "Lee Two"]));
    let parsed = read(&sheets, json!({}));
    assert_eq!(
        listed(&parsed),
        [
            ("Employees", "mapped", None, 0),
            ("Example", "skipped", Some("form"), 2)
        ]
    );
    let notes: Vec<_> = (parsed.notes.iter())
        .map(|n| (n.reason, n.blocking, n.sheet.as_str(), n.row, n.rows))
        .collect();
    let first = i32::try_from(example(&[]).len()).unwrap() + 1;
    let unread = ("form_rows_unread", false, "Example", Some(first), 2);
    assert_eq!(notes, [unread]);

    // Asked for, it is read like any other sheet, without the made-up people.
    let asked = read(
        &sheets,
        json!({ "sheets": { "Example": { "skip": false } } }),
    );
    let status = listed(&asked)[1];
    assert_eq!((status.1, status.3), ("needs_mapping", 2));
}

/// Rows pasted below the guide under headings no one could list are named too, and once the sheet
/// is asked for their heading row is offered.
#[test]
fn rows_pasted_on_the_guide_under_unknown_headings_are_named_and_can_be_read() {
    let mut guide = vec![vec![form_spec().guide.title.en.clone()], Vec::new()];
    let own: [[&str; 3]; 3] = [
        ["Wer", "Seit", "Ort"],
        ["Kim One", "2024-03-04", "Plant 1"],
        ["Lee Two", "2024-03-05", "Plant 1"],
    ];
    guide.extend(own.map(|row| row.map(str::to_owned).to_vec()));
    let mut sheets = form(&[header()], &guide);
    sheets[1].name = "Guide".into();
    let parsed = read(&sheets, json!({}));
    assert_eq!(listed(&parsed)[1], ("Guide", "skipped", Some("form"), 3));
    let note = &parsed.notes[0];
    assert_eq!((note.row, note.rows), (Some(3), 3));

    let asked = read(&sheets, json!({ "sheets": { "Guide": { "skip": false } } }));
    let sheet = &asked.shown[1];
    assert_eq!(sheet["status"], "needs_mapping");
    let offered = sheet["header_candidates"].to_string();
    assert!(offered.contains("Wer"), "{sheet}");
}

#[test]
fn the_roster_sheet_is_read_when_the_whole_example_is_pasted_over_it() {
    for marker in [true, false] {
        let mut sheets = form(&example(&["Kim One"]), &example(&[])).to_vec();
        sheets.truncate(if marker { 3 } else { 2 });
        let parsed = read(&sheets, json!({}));
        let rows = example_rows(false).len() as u64 + 1;
        assert_eq!(
            listed(&parsed),
            [("Employees", "needs_mapping", None, rows)]
        );
    }
}

/// The place a sheet names above its header comes with the report, for the file of skipped rows.
#[test]
fn the_place_above_the_header_is_reported() {
    let rows = [
        vec!["Company".into(), "Acme".into()],
        vec!["Workplace".into(), "Plant 1".into()],
        vec!["Name".into(), "Hire date".into(), "Job".into()],
        vec!["Kim One".into(), "2024-03-04".into(), "Sales".into()],
    ];
    let mapping = json!({ "sheets": { "People": { "header_row": 3, "columns": {
        "A": "name", "B": "hire_date", "C": "job" } } } });
    let parsed = read(&[sheet("People", &rows)], mapping);
    assert_eq!(
        parsed.shown[0]["place"],
        json!({ "company": "Acme", "workplace": "Plant 1" })
    );
    assert!(
        parsed.sheets[0].get("place").is_none(),
        "never stored with the run"
    );
}

/// The marker maps the note by its key whatever stands in it, so the cell itself has to say it.
#[test]
fn a_registration_number_in_another_field_is_left_out_and_its_cell_named() {
    let columns = form_columns(false);
    let at = |key: &str| columns.iter().position(|c| c.key == key).unwrap();
    let mut row = person("Kim One");
    row[at("register_note")] = "Card 900101-1234567".into();
    row[at("job")] = "900101-1234567".into();
    let sheets = [
        sheet("Employees", &[header(), row]),
        sheet(MARKER_SHEET, &marker_rows(false)),
    ];
    let parsed = read(&sheets, json!({}));
    let said: Vec<_> = (parsed.notes.iter())
        .map(|n| (n.reason, n.cell.clone().unwrap()))
        .collect();
    let cell = |key: &str| cell_ref(u32::try_from(at(key)).unwrap(), 1);
    assert_eq!(
        said,
        [
            ("fact_invalid", cell("job")),
            ("fact_invalid", cell("register_note"))
        ]
    );
    let row = &parsed.rows[0];
    let stored = format!("{:?} {:?}", row.raw_row, row.canonical);
    assert!(!stored.contains("1234567") && parsed.staged_facts.is_empty());
}
