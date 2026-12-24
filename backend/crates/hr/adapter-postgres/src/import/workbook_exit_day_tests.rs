// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit column whose heading leaves the day open is asked about once a file, by one person's
//! date; the answer decides the last working day every row records.
#![allow(clippy::unwrap_used)]
use serde_json::json;

use super::own_sheet_tests::sheet;
use super::*;
use console_hr_domain::import::form::{MARKER_SHEET, form_columns, marker_rows};
use uuid::Uuid;

type Memory = BTreeMap<String, Option<String>>;

fn read(sheets: &[GridSheet], memory: &Memory, mapping: Value) -> ParsedEmployeeImportWorkbook {
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: None,
    };
    let mapping: WorkbookMappingRequest = serde_json::from_value(mapping).unwrap();
    parse_workbook(&ctx, sheets, memory, &mapping).unwrap()
}

fn staff(name: &str, exit: &str, dates: [&str; 3]) -> GridSheet {
    let words = |row: [&str; 3]| row.map(str::to_owned).to_vec();
    sheet(
        name,
        &[
            words(["name", "hire_date", exit]),
            words(["Kim One", "2024-03-04", dates[0]]),
            words(["Lee Two", "2023-01-02", dates[1]]),
            words(["Park Three", "2022-01-03", dates[2]]),
        ],
    )
}

fn mapped(day: Option<&str>) -> Value {
    let mut sheet =
        json!({ "header_row": 1, "columns": { "A": "name", "B": "hire_date", "C": "exit_date" } });
    if let Some(day) = day {
        sheet["exit_day"] = day.into();
    }
    sheet
}

fn exits(parsed: &ParsedEmployeeImportWorkbook) -> Vec<Option<&str>> {
    (parsed.rows.iter())
        .map(|row| row.canonical.as_ref().unwrap().exit_date.as_deref())
        .collect()
}

const DATES: [&str; 3] = ["", "2026-03-01", "2026-02-01"];

#[test]
fn an_open_exit_column_is_asked_about_by_the_first_person_with_a_date() {
    let file = [staff("Staff", "Left on", DATES)];
    let asked = read(
        &file,
        &Memory::new(),
        json!({ "sheets": { "Staff": mapped(None) } }),
    );
    let report = &asked.shown[0];
    assert_eq!(report["status"], "needs_mapping");
    assert_eq!(
        report["exit_day"],
        json!({
            "label": "Left on", "column": "C", "name": "Lee Two",
            "date": "2026-03-01", "day_before": "2026-02-28", "answer": null,
        })
    );
    // Nobody is read, or stored with the run, before the answer.
    assert!(asked.rows.is_empty());
    assert_eq!(
        asked.sheets[0]["exit_day"],
        json!({ "label": "Left on", "answer": null })
    );
    for (day, read_as) in [
        ("last_day", [None, Some("2026-03-01"), Some("2026-02-01")]),
        ("day_after", [None, Some("2026-02-28"), Some("2026-01-31")]),
    ] {
        let mapping = json!({ "sheets": { "Staff": mapped(Some(day)) } });
        let parsed = read(&file, &Memory::new(), mapping);
        assert_eq!(parsed.shown[0]["status"], "mapped", "{day}");
        assert_eq!(exits(&parsed), read_as, "{day}");
    }
}

/// One answer does for the file's other sheets, and for the next file with that heading.
#[test]
fn the_answer_is_given_once_and_remembered_with_the_mapping() {
    let file = ["Staff", "Branch"].map(|name| staff(name, "Left on", ["2026-03-01"; 3]));
    let mapping =
        json!({ "sheets": { "Staff": mapped(Some("day_after")), "Branch": mapped(None) } });
    let parsed = read(&file, &Memory::new(), mapping);
    assert_eq!(exits(&parsed), [Some("2026-02-28"); 6]);
    let memory: Memory = parsed.remembered.into_iter().collect();
    // The next file: its columns are confirmed as before, and the question is already answered.
    let next = [staff("Staff", "Left  on", ["2026-04-01"; 3])];
    let seen = read(&next, &memory, json!({}));
    assert_eq!(seen.shown[0]["exit_day"]["answer"], "day_after");
    let parsed = read(
        &next,
        &memory,
        json!({ "sheets": { "Staff": mapped(None) } }),
    );
    assert_eq!(exits(&parsed), [Some("2026-03-31"); 3]);
    // Another answer goes before it.
    let mapping = json!({ "sheets": { "Staff": mapped(Some("last_day")) } });
    assert_eq!(
        exits(&read(&next, &memory, mapping)),
        [Some("2026-04-01"); 3]
    );
}

#[test]
fn nothing_is_asked_where_the_heading_says_the_day_or_nobody_left() {
    for (heading, dates) in [
        ("exit_date", ["2026-03-01"; 3]),
        ("Last working day", ["2026-03-01"; 3]),
        ("Left on", [""; 3]),
        ("Left on", ["still here"; 3]),
    ] {
        let file = [staff("Staff", heading, dates)];
        let mapping = json!({ "sheets": { "Staff": mapped(None) } });
        let parsed = read(&file, &Memory::new(), mapping);
        assert_eq!(parsed.shown[0]["status"], "mapped", "{heading}");
        assert!(parsed.shown[0].get("exit_day").is_none(), "{heading}");
        let written = dates.map(|day| (!day.is_empty()).then_some(day));
        assert_eq!(exits(&parsed), written, "{heading}");
    }
}

/// The form's heading says the day. An earlier copy's did not, so a former employee on one is
/// asked about, and the form is read once that is answered.
#[test]
fn only_an_earlier_copy_of_the_form_with_a_former_employee_is_asked() {
    let columns = form_columns(false);
    let exit = columns.iter().position(|c| c.key == "exit_date").unwrap();
    let person: Vec<String> = (columns.iter())
        .map(|c| match c.key {
            "name" => "Kim One".to_owned(),
            "hire_date" => "2024-03-04".to_owned(),
            "exit_date" => "2026-03-01".to_owned(),
            _ => String::new(),
        })
        .collect();
    let copy = |heading: &str| {
        let mut header: Vec<_> = columns.iter().map(|c| c.header.clone()).collect();
        let mut marker = marker_rows(false);
        header[exit] = heading.to_owned();
        for row in &mut marker {
            if row[0] == "column" && row[1] == "exit_date" {
                row[2] = heading.to_owned();
            }
        }
        [
            sheet("Employees", &[header, person.clone()]),
            sheet(MARKER_SHEET, &marker),
        ]
    };
    let now = read(&copy("Last working day"), &Memory::new(), json!({}));
    assert_eq!(now.shown[0]["status"], "mapped");
    assert_eq!(exits(&now), [Some("2026-03-01")]);
    let earlier = copy("Exit date");
    let asked = read(&earlier, &Memory::new(), json!({}));
    assert_eq!(asked.shown[0]["status"], "needs_mapping");
    assert_eq!(asked.shown[0]["exit_day"]["day_before"], "2026-02-28");
    let mapping = json!({ "sheets": { "Employees": { "exit_day": "day_after" } } });
    let parsed = read(&earlier, &Memory::new(), mapping);
    assert_eq!(parsed.shown[0]["columns"][0]["source"], "form");
    assert_eq!(exits(&parsed), [Some("2026-02-28")]);
}
