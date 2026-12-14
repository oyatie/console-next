// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use super::codes;
use super::dimension::check_hidden_columns;

fn sheet(cols: &str) -> String {
    format!("<worksheet><dimension ref='A1'/><cols>{cols}</cols><sheetData/></worksheet>")
}

#[test]
fn many_overlapping_hidden_ranges_are_merged_not_expanded_one_by_one() {
    let xml = sheet(&"<col min='1' max='16384' hidden='1'/>".repeat(1_000));
    let started = Instant::now();
    let hidden = check_hidden_columns(xml.as_bytes()).unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(hidden, (0..16_384).collect::<Vec<u32>>());
    let xml = sheet(
        "<col min='5' max='9' hidden='1'/><col min='2' max='6' hidden='1'/><col min='4' max='4' hidden='1'/>",
    );
    assert_eq!(
        check_hidden_columns(xml.as_bytes()),
        Ok(vec![1, 2, 3, 4, 5, 6, 7, 8])
    );
}

#[test]
fn more_col_elements_than_a_sheet_has_columns_are_refused() {
    let at_cap = sheet(&"<col min='1' max='1' width='9'/>".repeat(16_384));
    assert!(check_hidden_columns(at_cap.as_bytes()).is_ok());
    let over = sheet(&"<col min='1' max='1' width='9'/>".repeat(16_385));
    assert_eq!(
        check_hidden_columns(over.as_bytes()),
        Err(codes::GRID_TOO_LARGE)
    );
}
