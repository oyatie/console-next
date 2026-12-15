// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use super::*;
use crate::import::grid::{Cell, GridRow, GridSheet};

fn sheet(cells: &[(u32, u32, &str)]) -> GridSheet {
    let mut rows: Vec<GridRow> = Vec::new();
    for (row, column, text) in cells {
        let cell = (*column, Cell::Text((*text).into()));
        match rows.iter_mut().find(|r| r.index == *row) {
            Some(r) => r.cells.push(cell),
            None => rows.push(GridRow {
                index: *row,
                cells: vec![cell],
            }),
        }
    }
    GridSheet {
        name: "Roster".into(),
        rows,
        hidden_columns: Vec::new(),
    }
}

#[test]
fn the_entity_and_workplace_labelled_above_the_header_are_read_with_their_cells() {
    let place = file_place(
        &sheet(&[
            (1, 0, "Company name"),
            (1, 3, "Synthetic Entity"),
            (2, 0, "Workplace"),
            (2, 3, "Synthetic Site"),
            (3, 0, "Unrelated note"),
            (4, 0, "Employee Name"),
            (5, 0, "Workplace"),
            (5, 1, "Not above the header"),
        ]),
        4,
    );
    let company = place.company.unwrap();
    assert_eq!(company.label_cell, "A2");
    assert_eq!(
        company.value,
        Some(("Synthetic Entity".to_owned(), "D2".to_owned()))
    );
    let workplace = place.workplace.unwrap();
    assert_eq!(workplace.label_cell, "A3");
    assert_eq!(
        workplace.value,
        Some(("Synthetic Site".to_owned(), "D3".to_owned()))
    );
}

#[test]
fn a_label_with_nothing_beside_it_is_read_as_blank_and_no_label_as_no_place() {
    let place = file_place(
        &sheet(&[(0, 0, "Company"), (1, 0, "Workplace"), (1, 2, "  ")]),
        3,
    );
    assert_eq!(place.company.unwrap().value, None);
    assert_eq!(place.workplace.unwrap().value, None);
    let none = file_place(&sheet(&[(0, 0, "Staff list"), (1, 0, "Name")]), 1);
    assert!(none.company.is_none() && none.workplace.is_none());
}

#[test]
fn a_blank_label_value_stops_at_the_next_label_on_its_row() {
    let place = file_place(
        &sheet(&[
            (0, 0, "Company name"),
            (0, 2, "Workplace"),
            (0, 3, "Synthetic Site"),
            (1, 0, "Employee Name"),
        ]),
        1,
    );
    let company = place.company.unwrap();
    assert_eq!((company.label_cell.as_str(), company.value), ("A1", None));
    assert_eq!(
        place.workplace.unwrap().value,
        Some(("Synthetic Site".to_owned(), "D1".to_owned()))
    );
}
