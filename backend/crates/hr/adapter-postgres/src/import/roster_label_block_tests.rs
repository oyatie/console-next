// SPDX-License-Identifier: LicenseRef-Proprietary
//! A label-block roster maps itself with no operator input, and its template rows stay out.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use console_hr_domain::import::detect::{
    SheetDetection, SheetMappingRequest, WorkbookMappingRequest, detect,
};
use console_hr_domain::import::file_place::file_place;
use console_hr_domain::import::grid::column_letter;
use uuid::Uuid;

use super::roster_label_block_sheet::{
    COMPANY, HOLDER, HOMED, PAY, SHEET, UNHOMED, WORKPLACE, header, sheet,
};
use crate::import::parsed::ImportRowStatus;
use crate::import::sheet::SheetContext;
use crate::import::workbook::parse_workbook;

#[test]
fn a_label_block_roster_maps_itself_and_keeps_its_template_rows_out() {
    let sheet = sheet(["000000-0000000", "000000-0000000"]);
    let Ok(SheetDetection::Mapped {
        header_row,
        columns,
    }) = detect(&sheet, &BTreeMap::new(), None)
    else {
        panic!("the roster must map itself")
    };
    assert_eq!(header_row + 1, 5);
    for (at, label, want) in header() {
        let got = columns
            .iter()
            .find(|c| c.column == at)
            .and_then(|c| c.target);
        assert_eq!(got, want, "{} {label}", column_letter(at));
    }
    let place = file_place(&sheet, header_row);
    assert_eq!(place.company.unwrap().value.unwrap().0, COMPANY);
    assert_eq!(place.workplace.unwrap().value.unwrap().0, WORKPLACE);

    // The suggestions confirmed as they stand, as one click in the column editor does.
    let confirmed = SheetMappingRequest {
        header_row: Some(header_row + 1),
        columns: columns
            .iter()
            .filter(|c| c.target.is_some())
            .map(|c| (column_letter(c.column), c.target.map(str::to_owned)))
            .collect(),
        ..SheetMappingRequest::default()
    };
    let mapping = WorkbookMappingRequest {
        sheets: BTreeMap::from([(SHEET.to_owned(), confirmed)]),
    };
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault: None,
    };
    let parsed = parse_workbook(&ctx, &[sheet], &BTreeMap::new(), &mapping).unwrap();
    assert_eq!(parsed.rows.len(), 10, "the template rows are kept");
    let people: Vec<_> = parsed
        .rows
        .iter()
        .filter(|r| r.row_status == ImportRowStatus::Candidate)
        .collect();
    assert_eq!(people.len(), 2);
    for person in people {
        assert_eq!(person.company, COMPANY);
        let canonical = person.canonical.as_ref().unwrap();
        assert_eq!(canonical.workplace.as_deref(), Some(WORKPLACE));
        let stored = format!(
            "{} {}",
            person.raw_row,
            serde_json::to_value(canonical).unwrap()
        );
        let kept = PAY.iter().chain(&UNHOMED).find(|v| stored.contains(**v));
        assert_eq!(kept, None, "{stored}");
        for (target, value) in HOMED {
            assert_eq!(
                canonical.facts.get(target).map(String::as_str),
                Some(value),
                "{target}"
            );
        }
    }
    // The account holder's samples are hidden in the preview's column editor.
    let holder = parsed.shown[0]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["column"] == column_letter(HOLDER))
        .unwrap();
    // The third sample row is a template row, empty in this column.
    let hidden = serde_json::json!(["••••", "••••", null]);
    assert_eq!(holder["samples"], hidden, "{holder}");
    let template_rows = 8..=15;
    assert!(
        parsed
            .notes
            .iter()
            .all(|n| n.row.is_none_or(|row| !template_rows.contains(&row))),
        "{:?}",
        parsed.notes
    );
    let summaries = parsed
        .notes
        .iter()
        .filter(|n| n.reason == "summary_row_skipped");
    assert!(summaries.count() <= 1, "{:?}", parsed.notes);
}
