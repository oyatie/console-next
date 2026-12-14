// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use console_hr_domain::import::grid::{Cell, GridRow};
use console_hr_domain::import::rrn_value::{Rrn, RrnVault, SealedRrn, VaultError};
use uuid::Uuid;

struct UnusedVault;
impl RrnVault for UnusedVault {
    fn seal(&self, _: Uuid, _: &Rrn) -> Result<SealedRrn, VaultError> {
        panic!("an unconfirmed column must never reach the vault")
    }
    fn blind_index(&self, _: Uuid, _: &Rrn) -> Vec<u8> {
        panic!("an unconfirmed column must never reach the vault")
    }
    fn open(&self, _: Uuid, _: &SealedRrn) -> Result<Rrn, VaultError> {
        panic!("an unconfirmed column must never reach the vault")
    }
}

#[test]
fn unconfirmed_suggestions_never_read_cells_or_call_the_vault() {
    let sheet = GridSheet {
        hidden_columns: Vec::new(),
        name: "Synthetic".into(),
        rows: [
            ["name", "rrn", "phone", "position"],
            [
                "Synthetic person",
                "900101-1000000",
                "01012345678",
                "Synthetic title",
            ],
        ]
        .iter()
        .enumerate()
        .map(|(r, cells)| GridRow {
            index: r as u32,
            cells: cells
                .iter()
                .enumerate()
                .map(|(c, text)| (c as u32, Cell::Text((*text).into())))
                .collect(),
        })
        .collect(),
    };
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: Some(&UnusedVault),
    };
    let memory = BTreeMap::from([("position".into(), Some("position".into()))]);
    let ordinary = GridSheet {
        hidden_columns: Vec::new(),
        name: sheet.name.clone(),
        rows: sheet
            .rows
            .iter()
            .map(|row| GridRow {
                index: row.index,
                cells: row
                    .cells
                    .iter()
                    .filter(|(column, _)| *column == 0 || *column == 3)
                    .cloned()
                    .collect(),
            })
            .collect(),
    };
    for sheet in [sheet, ordinary] {
        for mapping in [
            WorkbookMappingRequest::default(),
            serde_json::from_value(json!({
                "sheets": {"Synthetic": {"header_row": 1, "columns": {"A": "name"}}}
            }))
            .unwrap(),
        ] {
            let parsed =
                parse_workbook(&ctx, std::slice::from_ref(&sheet), &memory, &mapping).unwrap();
            assert!(parsed.rows.is_empty());
            assert!(parsed.identities.is_empty());
            assert!(parsed.phones.is_empty());
            assert!(parsed.remembered.is_empty());
            assert_eq!(parsed.shown[0]["status"], "needs_mapping");
            assert_eq!(parsed.shown[0]["needs_confirmation"], true);
            assert_eq!(parsed.shown[0]["rows"], 1);
            assert_eq!(parsed.sheets[0]["rows"], 1);
            assert_eq!(
                parsed.shown[0]["columns"].as_array().unwrap().len(),
                sheet.rows[0].cells.len()
            );
            assert_eq!(parsed.notes.len(), 1);
            assert_eq!(parsed.notes[0].reason, "sheet_needs_mapping");
        }
    }
}

#[test]
fn confirmation_counts_only_nonblank_data_rows_without_staging_them() {
    let sheet = GridSheet {
        hidden_columns: Vec::new(),
        name: "Synthetic".into(),
        rows: vec![
            GridRow {
                index: 0,
                cells: vec![(0, Cell::Text("name".into()))],
            },
            GridRow {
                index: 1,
                cells: vec![(0, Cell::Text("Synthetic person".into()))],
            },
            GridRow {
                index: 3,
                cells: vec![(0, Cell::Text(" ".into()))],
            },
            GridRow {
                index: 8,
                cells: vec![(0, Cell::Text("Another person".into()))],
            },
        ],
    };
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: Some(&UnusedVault),
    };
    let parsed = parse_workbook(
        &ctx,
        &[sheet],
        &BTreeMap::new(),
        &WorkbookMappingRequest::default(),
    )
    .unwrap();
    assert_eq!(parsed.shown[0]["rows"], 2);
    assert_eq!(parsed.sheets[0]["status"], "needs_mapping");
    assert_eq!(parsed.sheets[0]["needs_confirmation"], true);
    assert!(parsed.rows.is_empty());
}

#[test]
fn property_cells_become_json_without_panicking() {
    let mut seed = 0xDEAD_BEEF_CAFE_F00Du64;
    for _ in 0..2_000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let cell = match seed % 4 {
            0 => Cell::Float(f64::from_bits(seed >> 2)),
            1 => Cell::Int(seed as i64),
            2 => Cell::Text(format!("{seed:x}")),
            _ => Cell::Bool(seed.is_multiple_of(2)),
        };
        let value = crate::import::sheet::cell_json(Some(&cell));
        assert!(serde_json::to_string(&value).is_ok());
    }
}

#[test]
fn every_column_is_reported_by_its_own_letter_with_hidden_ones_marked() {
    let rows = [
        ["name", "Allowance", "Allowance", ""],
        ["Synthetic person", "1", "2", "#REF!"],
    ];
    let sheet = GridSheet {
        hidden_columns: vec![2, 3],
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
    for mapping in [
        WorkbookMappingRequest::default(),
        serde_json::from_value(json!({"sheets": {"Synthetic": {
            "header_row": 1, "columns": {"A": "name", "B": null, "C": null, "D": null}
        }}}))
        .unwrap(),
    ] {
        let parsed = parse_workbook(
            &ctx,
            std::slice::from_ref(&sheet),
            &BTreeMap::new(),
            &mapping,
        )
        .unwrap();
        let shown: Vec<(String, bool)> = parsed.shown[0]["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["column"].as_str().unwrap().to_owned(),
                    c["hidden"].as_bool().unwrap_or(false),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("A".into(), false),
                ("B".into(), false),
                ("C".into(), true),
                ("D".into(), true),
            ]
        );
    }
    let confirmed: WorkbookMappingRequest =
        serde_json::from_value(json!({"sheets": {"Synthetic": {
            "header_row": 1, "columns": {"A": "name", "B": null, "C": null, "D": null}
        }}}))
        .unwrap();
    let parsed = parse_workbook(
        &ctx,
        std::slice::from_ref(&sheet),
        &BTreeMap::new(),
        &confirmed,
    )
    .unwrap();
    let mut columns: Vec<(String, String, bool)> = parsed
        .columns
        .iter()
        .map(|c| (c.column.clone().unwrap(), c.source_header.clone(), c.hidden))
        .collect();
    columns.sort();
    assert_eq!(
        columns,
        [
            ("A".into(), "name".into(), false),
            ("B".into(), "Allowance".into(), false),
            ("C".into(), "Allowance".into(), true),
            ("D".into(), String::new(), true),
        ]
    );
}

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
