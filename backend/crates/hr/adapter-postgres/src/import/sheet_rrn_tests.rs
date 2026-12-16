// SPDX-License-Identifier: LicenseRef-Proprietary
//! A registration number cell that is there but cannot be read (synthetic values).

use console_hr_domain::import::classification::target_header_aliases;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::Cell;

use super::{Mirror, grid, parse};

#[test]
fn a_malformed_number_is_invalid_not_missing() {
    // The catalogue's own first headers for the name and the registration number.
    let header = [
        target_header_aliases("name")[0],
        target_header_aliases("rrn")[0],
    ];
    let mut cells = vec![
        (0, 0, Cell::Text(header[0].into())),
        (0, 1, Cell::Text(header[1].into())),
    ];
    // A good number, a short one, and a 7th digit of 9 and of 0.
    for (row, number) in [
        (1, "900101-1234567"),
        (2, "12-34"),
        (3, "900101-9234567"),
        (4, "900101-0234567"),
    ] {
        cells.push((row, 0, Cell::Text(format!("Person {row}"))));
        cells.push((row, 1, Cell::Text(number.into())));
    }
    let parsed = parse(
        &[grid("roster", &cells)],
        Some(&Mirror),
        &WorkbookMappingRequest::default(),
    );
    let errors: Vec<_> = (parsed.rows.iter())
        .map(|row| {
            row.canonical
                .as_ref()
                .unwrap()
                .rrn_validation_error
                .as_deref()
        })
        .collect();
    assert_eq!(
        errors,
        [
            None,
            Some("rrn_invalid"),
            Some("rrn_invalid"),
            Some("rrn_invalid")
        ]
    );
}
