// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every exit column of a sheet but our form's own is asked about, by one person's date; the answer
//! is for that column of that sheet in that file.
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
fn an_exit_column_is_asked_about_by_the_first_person_with_a_date() {
    let file = [staff("Staff", "Left on", DATES)];
    let asked = read(
        &file,
        &Memory::new(),
        json!({ "sheets": { "Staff": mapped(None) } }),
    );
    let mut column = json!({ "column": "C", "label": "Left on", "day": null });
    assert_eq!(asked.shown[0]["status"], "needs_mapping");
    // Nobody is read before the answer, and the person shown is never stored with the run.
    assert!(asked.rows.is_empty());
    assert_eq!(asked.sheets[0]["exit_columns"], json!([column]));
    column["asked"] = json!({
        "name": "Lee Two", "date": "2026-03-01", "day_before": "2026-02-28", "alone": 0,
    });
    assert_eq!(asked.shown[0]["exit_columns"], json!([column]));
    for (day, read_as) in [
        ("last_day", [None, Some("2026-03-01"), Some("2026-02-01")]),
        ("day_after", [None, Some("2026-02-28"), Some("2026-01-31")]),
        ("not_exit", [None, None, None]),
    ] {
        let mapping = json!({ "sheets": { "Staff": mapped(Some(day)) } });
        let parsed = read(&file, &Memory::new(), mapping);
        assert_eq!(parsed.shown[0]["status"], "mapped", "{day}");
        assert_eq!(parsed.sheets[0]["exit_columns"][0]["day"], day);
        assert_eq!(exits(&parsed), read_as, "{day}");
        // The row limit counts who works here, so a former employee is never among them.
        let statuses = (parsed.rows.iter())
            .map(|row| row.canonical.as_ref().unwrap().employment_status.as_str());
        let expected = read_as.map(|date| if date.is_some() { "EXITED" } else { "ACTIVE" });
        assert!(statuses.eq(expected), "{day}");
    }
}

/// The answer is for one column of one sheet: neither another sheet with the heading nor the next
/// file takes it.
#[test]
fn an_answer_is_given_to_no_other_column() {
    let dates = ["2026-03-01"; 3];
    let file = ["Staff", "Branch"].map(|name| staff(name, "Left on", dates));
    let one = json!({ "sheets": { "Staff": mapped(Some("day_after")), "Branch": mapped(None) } });
    let parsed = read(&file, &Memory::new(), one);
    assert_eq!(exits(&parsed), [Some("2026-02-28"); 3]);
    assert_eq!(parsed.shown[1]["status"], "needs_mapping");
    let both = json!({ "sheets": {
        "Staff": mapped(Some("day_after")), "Branch": mapped(Some("last_day")),
    } });
    let parsed = read(&file, &Memory::new(), both);
    let read_as = [[Some("2026-02-28"); 3], [Some("2026-03-01"); 3]].concat();
    assert_eq!(exits(&parsed), read_as);
    let memory: Memory = parsed.remembered.into_iter().collect();
    assert!(memory.keys().all(|key| !key.starts_with("exit_day")));
    let next = read(&file, &memory, json!({}));
    for sheet in &next.shown {
        assert_eq!(sheet["exit_columns"][0]["day"], Value::Null);
        assert_eq!(sheet["exit_columns"][0]["asked"]["date"], "2026-03-01");
    }
    assert!(next.rows.is_empty());
}

#[test]
fn a_column_is_asked_about_unless_it_is_ours_or_empty() {
    let person = json!({
        "name": "Kim One", "date": "2026-03-01", "day_before": "2026-02-28", "alone": 0,
    });
    let nobody = json!({ "name": null, "date": null, "day_before": null, "alone": 0 });
    for (heading, dates, asked) in [
        ("Last working day", ["2026-03-01"; 3], None),
        ("Left on", [""; 3], None),
        ("exit_date", ["2026-03-01"; 3], Some(&person)),
        ("", ["2026-03-01"; 3], Some(&person)),
        ("Left on", ["still here"; 3], Some(&nobody)),
        ("Left on", ["9999-12-31"; 3], Some(&nobody)),
    ] {
        let file = [staff("Staff", heading, dates)];
        let mapping = json!({ "sheets": { "Staff": mapped(None) } });
        let parsed = read(&file, &Memory::new(), mapping);
        let column = &parsed.shown[0]["exit_columns"][0];
        assert_eq!(column.get("asked"), asked, "{heading}");
        assert_eq!(parsed.rows.is_empty(), asked.is_some(), "{heading}");
    }
}

/// Every filled exit cell is kept as the file has it, and the sheet says how many people have a
/// date in one column alone.
#[test]
fn each_exit_cell_is_kept_with_its_heading_and_text() {
    let words = |row: [&str; 6]| row.map(str::to_owned).to_vec();
    let file = |rows: [[&str; 6]; 2]| {
        let head = [
            "name",
            "hire_date",
            "Last working day",
            "Left on",
            "Insured",
            "Insured",
        ];
        [sheet(
            "Staff",
            &[words(head), words(rows[0]), words(rows[1])],
        )]
    };
    let people = [
        [
            "Kim One",
            "2024-03-04",
            "2026-02-28",
            "2026-03-01",
            "20.12.31",
            "",
        ],
        ["Lee Two", "2024-03-04", "", "2026-03-01", "", ""],
    ];
    let exit = "exit_date";
    let columns =
        json!({ "A": "name", "B": "hire_date", "C": exit, "D": exit, "E": exit, "F": exit });
    let mut staff = json!({ "header_row": 1, "columns": columns });
    let mapping = |staff: &Value| json!({ "sheets": { "Staff": staff } });
    let alone = |people| {
        let asked = read(&file(people), &Memory::new(), mapping(&staff));
        [1, 2].map(|at| asked.shown[0]["exit_columns"][at]["asked"]["alone"].clone())
    };
    assert_eq!(alone(people), [json!(1), json!(0)]);
    // A text that is no date is nobody's date.
    let [kim, mut lee] = people;
    lee[3] = "#N/A";
    assert_eq!(alone([kim, lee]), [json!(0), json!(0)]);
    // A two-digit year is read as its day, and shown as it is written.
    staff["exit_day"] = json!({ "D": "day_after", "E": "not_exit" });
    let parsed = read(&file(people), &Memory::new(), mapping(&staff));
    assert_eq!(exits(&parsed), [Some("2026-02-28"); 2]);
    let left = |text| {
        json!({ "column": "D", "label": "Left on", "text": text, "day": "day_after",
                "last": "2026-02-28" })
    };
    let own = json!({ "column": "C", "label": "Last working day", "text": "2026-02-28",
                      "day": "last_day", "last": "2026-02-28" });
    let insured = json!({ "column": "E", "label": "Insured (E)", "text": "20.12.31",
                          "day": "not_exit", "last": null });
    let kept = |row: usize| parsed.rows[row].source_metadata["exit_cells"].clone();
    assert_eq!(kept(0), json!([own, left("2026-03-01"), insured]));
    assert_eq!(kept(1), json!([left("2026-03-01")]));
}

/// A number shaped like a resident registration number is neither a date nor ever shown.
#[test]
fn a_registration_number_under_an_exit_column_is_named_by_its_place_alone() {
    let file = [staff(
        "Staff",
        "Last working day",
        ["900101-1234567", "", ""],
    )];
    let mapping = json!({ "sheets": { "Staff": mapped(None) } });
    let parsed = read(&file, &Memory::new(), mapping);
    assert_eq!(exits(&parsed), [None; 3]);
    assert_eq!(parsed.rows[0].source_metadata["exit_cells"], json!([]));
    let named: Vec<_> = (parsed.notes.iter())
        .map(|note| (note.reason, note.cell.as_deref()))
        .collect();
    assert_eq!(named, [("fact_invalid", Some("C2"))]);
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
    let column = &asked.shown[0]["exit_columns"][0];
    assert_eq!(column["asked"]["day_before"], "2026-02-28");
    let at = column["column"].as_str().unwrap();
    let mapping = json!({ "sheets": { "Employees": { "exit_day": { at: "day_after" } } } });
    let parsed = read(&earlier, &Memory::new(), mapping);
    assert_eq!(parsed.shown[0]["columns"][0]["source"], "form");
    assert_eq!(exits(&parsed), [Some("2026-02-28")]);
}
