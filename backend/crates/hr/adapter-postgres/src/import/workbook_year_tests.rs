// SPDX-License-Identifier: LicenseRef-Proprietary
//! A two-digit year is read against the base date the mapping approves, else the upload day.
#![allow(clippy::unwrap_used)]
use serde_json::json;

use super::*;
use console_hr_domain::import::cells::read_two_digit_year;
use console_hr_domain::import::grid::{Cell, GridRow};
use uuid::Uuid;

#[test]
fn two_digit_years_are_read_against_the_approved_base_else_the_upload_day() {
    let rows = [
        ["name", "hired", "left"],
        ["Synthetic one", "05.07.01", "98.03.02"],
        ["Synthetic two", "30.01.01", ""],
    ];
    let sheet = GridSheet {
        hidden_columns: Vec::new(),
        name: "Synthetic".into(),
        rows: rows
            .iter()
            .enumerate()
            .map(|(r, cells)| GridRow {
                index: r as u32,
                cells: cells
                    .iter()
                    .enumerate()
                    .filter(|(_, text)| !text.is_empty())
                    .map(|(c, text)| (c as u32, Cell::Text((*text).into())))
                    .collect(),
            })
            .collect(),
    };
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: None,
    };
    let mapping = |base: Option<&str>| -> WorkbookMappingRequest {
        let mut sheet = json!({
            "header_row": 1, "columns": {"A": "name", "B": "hire_date", "C": "exit_date"},
            "exit_day": {"C": "last_day"}
        });
        if let Some(base) = base {
            sheet["two_digit_year_base"] = base.into();
        }
        serde_json::from_value(json!({"sheets": {"Synthetic": sheet}})).unwrap()
    };
    let dates = |parsed: &ParsedEmployeeImportWorkbook| -> Vec<(Option<String>, Option<String>)> {
        parsed
            .rows
            .iter()
            .map(|r| {
                let c = r.canonical.as_ref().unwrap();
                (c.hire_date.clone(), c.exit_date.clone())
            })
            .collect()
    };
    let read = |base| {
        parse_workbook(
            &ctx,
            std::slice::from_ref(&sheet),
            &BTreeMap::new(),
            &mapping(base),
        )
    };
    // Without an approved base date each reads against the upload day; a near coming day stays.
    let read_today = read(None).unwrap();
    assert_eq!(
        dates(&read_today),
        [
            (Some("2005-07-01".into()), Some("1998-03-02".into())),
            (Some("30.01.01".into()), None),
        ]
    );
    // The preview shows the day that was read.
    let samples = |parsed: &ParsedEmployeeImportWorkbook, column: usize| {
        parsed.shown[0]["columns"][column]["samples"].clone()
    };
    assert_eq!(samples(&read_today, 1), json!(["2005-07-01", "30.01.01"]));
    assert_eq!(samples(&read_today, 2), json!(["1998-03-02", null]));
    // An approved base wins over the upload day.
    let old_base = read(Some("1990-01-01")).unwrap();
    assert_eq!(
        dates(&old_base),
        [
            (Some("1905-07-01".into()), Some("98.03.02".into())),
            (Some("1930-01-01".into()), None),
        ]
    );
    assert_eq!(samples(&old_base, 1), json!(["1905-07-01", "1930-01-01"]));
    // With one, each reads in (base - 100 years, base]; one that could be a coming day stays.
    assert_eq!(
        dates(&read(Some("2026-12-14")).unwrap()),
        [
            (Some("2005-07-01".into()), Some("1998-03-02".into())),
            (Some("30.01.01".into()), None),
        ]
    );
    // Two digits that could name a day within ten years after the base stay a question.
    assert_eq!(
        read_two_digit_year("27.01.05", time::macros::date!(2026 - 12 - 15)),
        None
    );
    for refused in ["2999-01-01", "26.12.14", "soon"] {
        assert_eq!(
            read(Some(refused)).unwrap_err().code,
            "mapping_invalid",
            "{refused}"
        );
    }
}
