// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sheet's header candidates are shown as column samples are.
#![allow(clippy::unwrap_used)]
use super::*;
use console_hr_domain::import::grid::{Cell, GridRow};
use uuid::Uuid;

#[test]
fn header_candidate_cells_are_shown_as_samples_are() {
    let sheet = GridSheet {
        hidden_columns: Vec::new(),
        name: "Log".into(),
        rows: [
            ["Day", "Owner", "Task"],
            ["Monday", "******-*******", "Check"],
        ]
        .iter()
        .enumerate()
        .map(|(index, cells)| GridRow {
            index: index as u32,
            cells: cells
                .iter()
                .enumerate()
                .map(|(column, text)| (column as u32, Cell::Text((*text).into())))
                .collect(),
        })
        .collect(),
    };
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: None,
    };
    let parsed = parse_workbook(
        &ctx,
        &[sheet],
        &BTreeMap::new(),
        &WorkbookMappingRequest::default(),
    )
    .unwrap();
    let candidates = parsed.shown[0]["header_candidates"].to_string();
    assert!(
        candidates.contains("\"Owner\"") && candidates.contains("\"Check\""),
        "{candidates}"
    );
    assert!(candidates.contains("\"••••\""), "{candidates}");
    assert!(!candidates.contains("******"), "{candidates}");
}
