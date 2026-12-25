// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit column whose heading leaves the day open is asked about once, by one person's date; the
//! answer decides the last working day every row records. No exit date is lost for another column's
//! sake, in this file or the next.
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
        sheet["exit_day"] = json!({ "C": day });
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
    // Nobody is read before the answer, and the person shown is never stored with the run.
    assert!(asked.rows.is_empty());
    assert!(asked.sheets[0].get("exit_day").is_none());
    let columns = json!([{ "column": "C", "label": "Left on", "day": null, "open": true }]);
    assert_eq!(asked.sheets[0]["exit_columns"], columns);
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

/// One answer does for the file's later sheets and the next file, where the heading is the same.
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
    let at = asked.shown[0]["exit_day"]["column"].as_str().unwrap();
    let mapping = json!({ "sheets": { "Employees": { "exit_day": { at: "day_after" } } } });
    let parsed = read(&earlier, &Memory::new(), mapping);
    assert_eq!(parsed.shown[0]["columns"][0]["source"], "form");
    assert_eq!(exits(&parsed), [Some("2026-02-28")]);
}

/// What the sheet editor sends when a person confirms the sheets as they were read: every column
/// with its target, and the answers given.
fn confirmed(seen: &ParsedEmployeeImportWorkbook, sheets: &[(&str, Value)]) -> Value {
    let one = |(name, answers): &(&str, Value)| {
        let shown = (seen.shown.iter().find(|s| s["name"] == *name)).unwrap();
        let columns: serde_json::Map<_, _> = (shown["columns"].as_array().unwrap().iter())
            .map(|c| {
                (
                    c["column"].as_str().unwrap().to_owned(),
                    c["target"].clone(),
                )
            })
            .collect();
        let mapping = json!({ "header_row": 1, "columns": columns, "exit_day": answers });
        ((*name).to_owned(), mapping)
    };
    json!({ "sheets": sheets.iter().map(one).collect::<serde_json::Map<_, _>>() })
}

/// Reads, confirms and remembers a file: the exit date of its one person, or `None` when asked.
fn confirm(sheet: GridSheet, answers: Value, memory: &mut Memory) -> Option<String> {
    let file = [sheet];
    let seen = read(&file, memory, json!({}));
    let parsed = read(&file, memory, confirmed(&seen, &[("Staff", answers)]));
    let date = (parsed.rows.first()).map(|row| row.canonical.clone().unwrap().exit_date.unwrap());
    assert_eq!(
        date.is_none(),
        parsed.shown[0]["exit_day"]["answer"].is_null() && parsed.rows.is_empty()
    );
    memory.extend(parsed.remembered);
    date
}

/// Whichever exit columns a file has, and whatever an earlier one left in the memory, the next
/// file's dates are read or asked about.
#[test]
fn saving_one_file_never_loses_the_next_ones_exit_dates() {
    const SAYS: &str = "Last working day";
    const OPEN: &str = "termination date";
    let person = |cells: &[(&str, &str)]| {
        let row = |lead: &str, at: fn(&(&str, &str)) -> String| {
            let rest = cells.iter().map(at);
            std::iter::once(lead.to_owned())
                .chain(rest)
                .collect::<Vec<_>>()
        };
        let header = row("name", |c| c.0.to_owned());
        sheet("Staff", &[header, row("Kim One", |c| c.1.to_owned())])
    };
    let (says, open) = ((SAYS, "2026-02-28"), (OPEN, "2026-03-01"));
    let key = |label: &str| memory_key(label);
    // Saving a file with both headings once left the second out for the first one's sake.
    let before: [Memory; 3] = [
        Memory::new(),
        [(key(SAYS), None), (key(OPEN), Some("exit_date".into()))].into(),
        [(key(OPEN), None), (key(SAYS), Some("exit_date".into()))].into(),
    ];
    for memory in before {
        for first in [vec![open, says], vec![says, open], vec![says, (OPEN, "")]] {
            let mut memory = memory.clone();
            let read = confirm(person(&first), json!({}), &mut memory);
            assert_eq!(read.as_deref(), Some("2026-02-28"), "{first:?}");
            // The next file has one of the headings: its own, or the other's.
            let read = confirm(person(&[says]), json!({}), &mut memory);
            assert_eq!(read.as_deref(), Some("2026-02-28"), "{first:?}");
            assert_eq!(confirm(person(&[open]), json!({}), &mut memory), None);
            let answer = json!({ "B": "day_after" });
            let read = confirm(person(&[open]), answer, &mut memory);
            assert_eq!(read.as_deref(), Some("2026-02-28"), "{first:?}");
        }
    }
    // Beside a blank heading that says the day, the date is kept with its heading to be asked about.
    let beside = [person(&[(SAYS, ""), open])];
    let seen = read(&beside, &Memory::new(), json!({}));
    let parsed = read(
        &beside,
        &Memory::new(),
        confirmed(&seen, &[("Staff", json!({}))]),
    );
    assert_eq!(
        (exits(&parsed), &parsed.shown[0]["exit_day"]),
        (vec![None], &Value::Null)
    );
    let lone = json!([{ "label": OPEN, "date": "2026-03-01", "day": null }]);
    assert_eq!(parsed.rows[0].source_metadata["exit_alone"], lone);
    // Two dates that disagree are both kept for the dry run to ask about.
    let differ = person(&[(OPEN, "2026-03-31"), says]);
    let read = confirm(differ, json!({}), &mut Memory::new());
    assert_eq!(read.as_deref(), Some("2026-02-28, 2026-03-31"));
}

/// Another sheet's answer is for its own heading: saving one sheet again never turns the other's.
#[test]
fn an_answer_is_never_taken_from_another_heading() {
    let file = [
        staff("Staff", "Left on", ["2026-03-01"; 3]),
        staff("Branch", "termination date", ["2026-03-01"; 3]),
    ];
    let first = json!({ "sheets": {
        "Staff": mapped(Some("last_day")), "Branch": mapped(Some("day_after")),
    } });
    let memory: Memory = (read(&file, &Memory::new(), first).remembered)
        .into_iter()
        .collect();
    for answered in ["Staff", "Branch"] {
        let day = if answered == "Staff" {
            "last_day"
        } else {
            "day_after"
        };
        let mut sheets = json!({ "Staff": mapped(None), "Branch": mapped(None) });
        sheets[answered] = mapped(Some(day));
        let again = read(&file, &memory, json!({ "sheets": sheets }));
        let read_as = [[Some("2026-03-01"); 3], [Some("2026-02-28"); 3]].concat();
        assert_eq!(exits(&again), read_as, "{answered}");
        let kept: Memory = again.remembered.into_iter().collect();
        assert!(
            kept.iter()
                .all(|(key, answer)| memory.get(key) == Some(answer))
        );
    }
}

/// A person who leaves the only exit column out is not asked about it again.
#[test]
fn an_exit_column_a_person_left_out_stays_out() {
    let file = [staff("Staff", "termination date", ["2026-03-01"; 3])];
    let mut mapping = mapped(None);
    mapping["columns"]["C"] = Value::Null;
    let parsed = read(
        &file,
        &Memory::new(),
        json!({ "sheets": { "Staff": mapping } }),
    );
    assert_eq!(exits(&parsed), [None; 3]);
    let memory: Memory = parsed.remembered.into_iter().collect();
    let next = read(&file, &memory, json!({}));
    assert_eq!(next.shown[0]["columns"][2]["source"], "remembered");
    assert_eq!(next.shown[0]["columns"][2]["target"], Value::Null);
    assert!(next.shown[0].get("exit_day").is_none());
}
