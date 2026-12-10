// SPDX-License-Identifier: LicenseRef-Proprietary
//! A new person is a name and a registration number. Fixtures written before that rule
//! name people only; this gives each named row a made-up registration number, the same
//! for the same name in every file (so a re-import finds the same person) and different
//! for a second person of that name in one sheet. A sheet that already says anything
//! about identity (a number or an identity type column, or a number in any cell) is left
//! as written, and so is a sheet without a name header.
use console_hr_domain::import::classification::{
    employee_import_target_for_header, normalize_header_label,
};
use console_hr_domain::import::grid::{Cell, GridSheet};
use console_hr_domain::import::rrn::is_rrn_value;

/// The registration number header the fixtures add.
pub const HEADER: &str = "주민등록번호";

/// A made-up citizen number with a valid birth date and check digit, from `seed`.
pub fn synthetic_rrn(seed: &str) -> String {
    let hash = seed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let year = 60 + hash % 40;
    let month = 1 + (hash >> 8) % 12;
    let day = 1 + (hash >> 16) % 28;
    let sex = 1 + (hash >> 24) % 2;
    let serial = (hash >> 32) % 100_000;
    let body = format!("{year:02}{month:02}{day:02}{sex}{serial:05}");
    const WEIGHTS: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let sum: u32 = body
        .bytes()
        .zip(WEIGHTS)
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    format!("{}-{}{}", &body[..6], &body[6..], (11 - sum % 11) % 10)
}

fn target(cell: &Cell) -> Option<&'static str> {
    match cell {
        Cell::Text(text) => employee_import_target_for_header(&normalize_header_label(text)),
        _ => None,
    }
}

/// `sheet` with a registration number column for its named rows, when it has none.
pub fn with_registration_numbers(sheet: &GridSheet) -> GridSheet {
    let Some(header) = sheet.rows.iter().take(25).find(|row| {
        row.cells
            .iter()
            .any(|(_, cell)| target(cell) == Some("name"))
    }) else {
        return sheet.clone();
    };
    let says_identity = header
        .cells
        .iter()
        .any(|(_, cell)| matches!(target(cell), Some("rrn" | "id_type")))
        || sheet
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .any(|(_, cell)| is_rrn_value(&cell.text()));
    if says_identity {
        return sheet.clone();
    }
    let name_column = header
        .cells
        .iter()
        .find(|(_, cell)| target(cell) == Some("name"))
        .map(|(column, _)| *column);
    let column = 1 + sheet
        .rows
        .iter()
        .flat_map(|row| row.cells.iter().map(|(c, _)| *c))
        .max()
        .unwrap_or(0);
    let mut seen: Vec<String> = Vec::new();
    let mut out = sheet.clone();
    for row in &mut out.rows {
        let cell = if row.index == header.index {
            Some(HEADER.to_owned())
        } else if row.index > header.index {
            name_column
                .and_then(|c| row.get(c).map(Cell::text))
                .filter(|name| !name.is_empty())
                .map(|name| {
                    let twice = seen.iter().filter(|n| **n == name).count();
                    seen.push(name.clone());
                    synthetic_rrn(&format!("{name}#{twice}"))
                })
        } else {
            None
        };
        if let Some(text) = cell {
            row.cells.push((column, Cell::Text(text)));
        }
    }
    out
}

/// Every sheet of a workbook, as [`with_registration_numbers`].
pub fn all(sheets: &[GridSheet]) -> Vec<GridSheet> {
    sheets.iter().map(with_registration_numbers).collect()
}
