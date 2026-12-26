// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a sheet leaves out is named by its heading, with the field the catalogue maps it to.
#![allow(clippy::unwrap_used)]
use serde_json::json;

use super::own_sheet_tests::{self, sheet};
use super::*;
use crate::import::run_record::sheets::run_sheets;
use console_hr_domain::import::form::{MARKER_SHEET, marker_rows_with_reason};
use uuid::Uuid;

/// The sheet as it is read after a file whose columns under `forgotten` were left out.
fn read(rows: &[&[&str]], forgotten: &[&str], mapping: Value) -> ParsedEmployeeImportWorkbook {
    let rows: Vec<_> = (rows.iter())
        .map(|row| row.iter().map(|text| (*text).to_owned()).collect())
        .collect();
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: None,
    };
    let mut memory = BTreeMap::from([(memory_key("name"), Some("name".to_owned()))]);
    memory.extend(forgotten.iter().map(|label| (memory_key(label), None)));
    let mapping: WorkbookMappingRequest = serde_json::from_value(mapping).unwrap();
    parse_workbook(&ctx, &[sheet("Staff", &rows)], &memory, &mapping).unwrap()
}

#[test]
fn a_column_left_out_is_named_with_the_field_the_catalogue_knows() {
    let rows: &[&[&str]] = &[
        &["name", "Mobile", "Locker", "", "Remark", "Phone number"],
        &["Kim One", "01012345678", "B-117", "x", "", "0212345678"],
    ];
    let forgotten = ["Mobile", "Locker", "Remark", "Phone number"];
    let left = |column: &str, heading: &str| json!({ "column": column, "heading": heading });
    let known = |column: &str, heading: &str| {
        let mut left = left(column, heading);
        left["catalogue_target"] = "phone".into();
        left
    };
    let read_again = read(rows, &forgotten, json!({}));
    // Neither a column without a heading nor one without values is named.
    assert_eq!(
        read_again.shown[0]["left_out"],
        json!([
            known("B", "Mobile"),
            left("C", "Locker"),
            known("F", "Phone number")
        ])
    );
    assert!(
        read_again.sheets[0].get("left_out").is_none(),
        "never stored"
    );
    assert_eq!(
        run_sheets(&json!(read_again.sheets), true),
        json!([{ "name": "Staff", "status": "needs_mapping",
                 "left_out": [left("B", "Mobile"), left("C", "Locker"), left("F", "Phone number")] }])
    );

    // One column taken, the sheet still waits for a person and the others stay as they were.
    let taken = json!({ "sheets": { "Staff": { "header_row": 1, "columns": { "B": "phone" } } } });
    let taken = read(rows, &forgotten, taken);
    assert_eq!(taken.shown[0]["needs_confirmation"], true);
    assert_eq!(
        taken.shown[0]["left_out"],
        json!([left("C", "Locker"), known("F", "Phone number")])
    );
    let nothing = read(&[&["name"], &["Kim One"]], &[], json!({}));
    assert!(nothing.shown[0].get("left_out").is_none());
}

/// A row read as the header by mistake holds a person's data, and a heading's field never takes the
/// registration numbers of a column.
#[test]
fn no_number_is_named_and_no_other_field_is_offered_registration_numbers() {
    let rows: &[&[&str]] = &[
        &["name", "110-234-567890", "Registration number"],
        &["Kim One", "x", "900101-1234567"],
    ];
    let columns = json!({ "A": "name", "B": null, "C": null });
    let mapping = json!({ "sheets": { "Staff": { "header_row": 1, "columns": columns } } });
    let parsed = read(rows, &[], mapping);
    let left = json!([
        { "column": "B", "heading": "\u{2022}\u{2022}\u{2022}\u{2022}" },
        { "column": "C", "heading": "Registration number" }
    ]);
    assert_eq!(parsed.shown[0]["left_out"], left);
    assert_eq!(run_sheets(&json!(parsed.sheets), true)[0]["left_out"], left);
}

/// The rows that an import left out come back on our form with the reason before each: that column is
/// ours, however the sheet was confirmed.
#[test]
fn our_own_column_of_why_a_row_was_left_out_is_not_named() {
    let marker = marker_rows_with_reason(false);
    let head: Vec<String> = (marker.iter().filter(|row| row[0] == "column"))
        .map(|row| row[2].clone())
        .collect();
    let mut row = vec![String::new(); head.len()];
    row[0] = "No hire date".to_owned();
    row[1] = "Kim One".to_owned();
    let file = [
        sheet(&marker[1][1], &[head, row]),
        sheet(MARKER_SHEET, &marker),
    ];
    for (mapping, source) in [
        (json!({}), "form"),
        (
            json!({ "sheets": { &marker[1][1]: { "header_row": 1, "columns": { "A": null, "B": "name" } } } }),
            "operator",
        ),
    ] {
        let parsed = own_sheet_tests::read(&file, mapping);
        let first = &parsed.sheets[0]["columns"][0];
        assert_eq!(
            (&first["source"], &first["filled"]),
            (&json!(source), &json!(1))
        );
        assert!(parsed.shown[0].get("left_out").is_none(), "{source}");
        assert!(
            run_sheets(&json!(parsed.sheets), true)[0]
                .get("left_out")
                .is_none()
        );
    }
}

/// A run stored before columns were counted names none of them; a sheet left out whole has none.
#[test]
fn a_run_names_no_column_it_did_not_count() {
    let stored = json!([
        { "name": "Old", "status": "mapped", "rows": 1, "columns": [
            { "column": "A", "label": "name", "target": "name", "source": "operator" },
            { "column": "B", "label": "Mobile", "target": null, "source": "operator" }
        ] },
        { "name": "Notes", "status": "skipped", "rows": 0 }
    ]);
    assert_eq!(
        run_sheets(&stored, true),
        json!([
            { "name": "Old", "status": "mapped" },
            { "name": "Notes", "status": "skipped" }
        ])
    );
    assert_eq!(run_sheets(&Value::Null, true), json!([]));
}
