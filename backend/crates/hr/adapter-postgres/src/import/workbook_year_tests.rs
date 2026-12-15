// SPDX-License-Identifier: LicenseRef-Proprietary
//! A two-digit year is read only against the base date the mapping approves.
#![allow(clippy::unwrap_used)]
use super::*;
use console_hr_domain::import::grid::{Cell, GridRow};
use uuid::Uuid;

#[test]
fn two_digit_years_are_read_only_against_a_base_date_the_mapping_approves() {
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
            "header_row": 1, "columns": {"A": "name", "B": "hire_date", "C": "exit_date"}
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
    // Without an approved base date the cells stay as written: the plan asks for four digits.
    assert_eq!(
        dates(&read(None).unwrap()),
        [
            (Some("05.07.01".into()), Some("98.03.02".into())),
            (Some("30.01.01".into()), None),
        ]
    );
    // With one, each reads in (base - 100 years, base]; one that could be a coming day stays.
    assert_eq!(
        dates(&read(Some("2026-12-14")).unwrap()),
        [
            (Some("2005-07-01".into()), Some("1998-03-02".into())),
            (Some("30.01.01".into()), None),
        ]
    );
    for refused in ["2999-01-01", "26.12.14", "soon"] {
        assert_eq!(
            read(Some(refused)).unwrap_err().code,
            "mapping_invalid",
            "{refused}"
        );
    }
}
