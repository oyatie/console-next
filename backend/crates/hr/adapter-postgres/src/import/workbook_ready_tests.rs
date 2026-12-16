// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which sheets are read at once and which wait for a person's mapping.
#![allow(clippy::unwrap_used, clippy::panic)]
use super::*;
use console_hr_domain::import::grid::{Cell, GridRow};
use console_hr_domain::import::rrn_value::{Rrn, RrnVault, SealedRrn, VaultError};
use uuid::Uuid;

/// A sheet that must wait never reaches it.
struct NoVault;
impl RrnVault for NoVault {
    fn seal(&self, _: Uuid, _: &Rrn) -> Result<SealedRrn, VaultError> {
        panic!("a waiting sheet must never reach the vault")
    }
    fn blind_index(&self, _: Uuid, _: &Rrn) -> Vec<u8> {
        panic!("a waiting sheet must never reach the vault")
    }
    fn open(&self, _: Uuid, _: &SealedRrn) -> Result<Rrn, VaultError> {
        panic!("a waiting sheet must never reach the vault")
    }
}

fn sheet(rows: &[&[&str]]) -> GridSheet {
    GridSheet {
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
                    .map(|(c, text)| (c as u32, Cell::Text((*text).into())))
                    .collect(),
            })
            .collect(),
    }
}

fn read(
    sheet: &GridSheet,
    memory: &BTreeMap<String, Option<String>>,
    vault: Option<&dyn RrnVault>,
) -> ParsedEmployeeImportWorkbook {
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault,
    };
    let none = WorkbookMappingRequest::default();
    parse_workbook(&ctx, std::slice::from_ref(sheet), memory, &none).unwrap()
}

fn ready(parsed: &ParsedEmployeeImportWorkbook) -> bool {
    parsed.shown[0]["status"] == "mapped"
        && parsed.shown[0].get("needs_confirmation").is_none()
        && !parsed
            .notes
            .iter()
            .any(|n| n.reason == "sheet_needs_mapping")
}

#[test]
fn a_sheet_the_catalogue_reads_whole_with_no_restricted_column_is_ready_without_a_click() {
    let roster = sheet(&[
        &["name", "position", "hire_date", "salary"],
        &[
            "Synthetic person",
            "Synthetic title",
            "2024-03-04",
            "3000000",
        ],
    ]);
    let parsed = read(&roster, &BTreeMap::new(), Some(&NoVault));
    assert!(ready(&parsed), "{}", parsed.shown[0]);
    assert_eq!(parsed.rows.len(), 1);
}

#[test]
fn a_label_no_field_takes_or_a_restricted_target_only_the_catalogue_named_waits() {
    for header in [
        ["name", "Badge colour"],
        ["name", "rrn"],
        ["name", "Foreigner registration number"],
        ["name", "phone"],
    ] {
        let roster = sheet(&[&header, &["Synthetic person", "blue"]]);
        let parsed = read(&roster, &BTreeMap::new(), Some(&NoVault));
        assert!(!ready(&parsed), "{header:?}");
        assert_eq!(parsed.shown[0]["needs_confirmation"], true, "{header:?}");
        assert!(parsed.rows.is_empty() && parsed.identities.is_empty());
    }
}

#[test]
fn a_restricted_column_this_tenant_mapped_before_is_ready_without_a_click() {
    for label in ["rrn", "Foreigner registration number"] {
        let roster = sheet(&[&["name", label], &["Synthetic person", ""]]);
        let memory = BTreeMap::from([(memory_key(label), Some("rrn".to_owned()))]);
        let parsed = read(&roster, &memory, None);
        assert!(ready(&parsed), "{label}: {}", parsed.shown[0]);
        assert_eq!(parsed.rows.len(), 1);
        // A different answer remembered for the label is no confirmation of this one.
        let other = BTreeMap::from([(memory_key(label), Some("phone".to_owned()))]);
        let parsed = read(&roster, &other, Some(&NoVault));
        assert!(!ready(&parsed), "{label}");
    }
}

#[test]
fn a_person_who_maps_the_sheet_leaves_a_label_no_field_takes_out() {
    let roster = sheet(&[&["name", "Badge colour"], &["Synthetic person", "blue"]]);
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: Some(&NoVault),
    };
    let mapping: WorkbookMappingRequest = serde_json::from_value(json!({
        "sheets": {"Synthetic": {"header_row": 1, "columns": {"A": "name"}}}
    }))
    .unwrap();
    let parsed = parse_workbook(
        &ctx,
        std::slice::from_ref(&roster),
        &BTreeMap::new(),
        &mapping,
    )
    .unwrap();
    assert!(ready(&parsed), "{}", parsed.shown[0]);
    assert_eq!(parsed.rows.len(), 1);
}

#[test]
fn confirmation_counts_only_nonblank_data_rows_without_staging_them() {
    let sheet = GridSheet {
        hidden_columns: Vec::new(),
        name: "Synthetic".into(),
        rows: vec![
            // The registration number column only the catalogue named keeps the sheet waiting.
            GridRow {
                index: 0,
                cells: vec![
                    (0, Cell::Text("name".into())),
                    (1, Cell::Text("rrn".into())),
                ],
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
        vault: Some(&NoVault),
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
