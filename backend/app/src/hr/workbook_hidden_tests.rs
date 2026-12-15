// SPDX-License-Identifier: LicenseRef-Proprietary
//! The columns a workbook hides, read per sheet. Values here are synthetic.
#![allow(clippy::unwrap_used)]

use super::*;
use console_hr_adapter_postgres::import::caps::default_caps;

#[test]
fn each_sheet_carries_the_columns_the_workbook_hides() {
    let mut book = umya_spreadsheet::new_file();
    let roster = book.sheet_by_name_mut("Sheet1").unwrap();
    roster.set_name("Roster");
    for (at, label) in ["A1", "B1", "C1", "D1"]
        .into_iter()
        .zip(["name", "x", "y", "z"])
    {
        roster.cell_mut(at).set_value(label);
    }
    roster.column_dimension_mut("B").set_hidden(true);
    roster.column_dimension_mut("C").set_hidden(true);
    book.new_sheet("Other")
        .unwrap()
        .cell_mut("A1")
        .set_value("name");
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes).unwrap();
    let sheets = read_workbook(&bytes, &default_caps().unwrap()).unwrap();
    assert_eq!(sheets[0].hidden_columns, vec![1, 2]);
    assert!(sheets[1].hidden_columns.is_empty());
}
