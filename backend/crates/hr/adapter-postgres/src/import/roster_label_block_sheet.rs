// SPDX-License-Identifier: LicenseRef-Proprietary
//! A made-up roster in a common client layout: a label block naming the company and the
//! workplace above the header (row 5), two people, then eight template rows that hold only
//! a running number and formula results, with hidden columns. Every Korean header word is
//! read from the import catalogues (no Hangul is written in test code); a header no field
//! or restricted word names is a plain English stand-in of the same kind.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use console_hr_domain::import::classification::employee_import_field_for_target;
use console_hr_domain::import::grid::{Cell, GridRow, GridSheet};

pub const SHEET: &str = "Roster";
pub const COMPANY: &str = "Synthetic Holdings Co.";
pub const WORKPLACE: &str = "Plant 2 Synthetic";
/// Pay cells written in the people rows; none may be stored.
pub const PAY: [&str; 4] = ["10030", "120000", "50000", "000-000000-00000"];
/// Cells under headers no field takes (home address, bank, account holder); none may be stored.
pub const UNHOMED: [&str; 3] = ["Synthetic street 1", "Synthetic Bank", "M. Holder"];
/// Roster facts with a field (nationality, residence status, first hire date, leave
/// base date, work arrangement): stored as the row gives them.
pub const HOMED: [(&str, &str); 5] = [
    ("nationality", "VN"),
    ("residence_status", "E-9"),
    ("first_hire_date", "2019-03-02"),
    ("leave_base_date", "2020-04-01"),
    ("work_arrangement", "Rotation"),
];
/// The account holder column.
pub const HOLDER: u32 = 19;

fn alias(target: &str, at: usize) -> String {
    employee_import_field_for_target(target).unwrap().aliases[at].to_owned()
}

/// The shared restricted header words, in the order the catalogue lists them.
fn restricted() -> Vec<String> {
    let rules: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .unwrap();
    let words = rules["restrictedFragmentsKo"].as_array().unwrap();
    words
        .iter()
        .map(|w| w.as_str().unwrap().to_owned())
        .collect()
}

/// A word with `gap` between its letters, as a header typed to fill a wide cell.
fn spaced(word: &str, gap: &str) -> String {
    word.chars().map(String::from).collect::<Vec<_>>().join(gap)
}

/// `(0-based column, header)` of the header row, with the target each must take.
pub fn header() -> Vec<(u32, String, Option<&'static str>)> {
    let fragment = restricted();
    let word = |at: usize| fragment[at].clone();
    let (pay_hourly, ordinary, allowance) = (word(2), word(3), word(4));
    vec![
        (0, "No.".into(), None),
        (1, alias("job", 5), Some("job")),
        (2, alias("position", 0), Some("position")),
        (3, alias("org_unit", 14), Some("org_unit")),
        (4, alias("work_arrangement", 0), Some("work_arrangement")),
        (5, alias("crew", 0), Some("crew")),
        (6, spaced(&alias("name", 0), "  "), Some("name")),
        (
            7,
            alias("leave_settlement_basis", 0),
            Some("leave_settlement_basis"),
        ),
        (8, alias("nationality", 0), Some("nationality")),
        (9, alias("residence_status", 0), Some("residence_status")),
        (10, alias("rrn", 1), Some("rrn")),
        (11, alias("first_hire_date", 0), Some("first_hire_date")),
        (12, spaced(&alias("hire_date", 0), " "), Some("hire_date")),
        (13, alias("leave_base_date", 0), Some("leave_base_date")),
        (14, alias("exit_date", 0), Some("exit_date")),
        (15, alias("phone", 7), Some("phone")),
        // A bare address header is the home address field: restricted, staged apart.
        (16, rules_word("pii2AddrFragmentKo"), Some("address")),
        (17, word(10), None),
        (18, word(11), None),
        (19, "Account holder".into(), None),
        (20, "Daily contracted hours".into(), None),
        (21, "Monthly contracted hours".into(), None),
        (22, format!("Base {pay_hourly}"), None),
        (23, format!("{ordinary}{pay_hourly}"), None),
        (24, format!("{}{allowance}", alias("position", 0)), None),
        (25, "Meal allowance".into(), None),
        (26, "Night allowance".into(), None),
        (27, "Family allowance".into(), None),
        (30, word(5), None),
        (31, word(6), None),
        (32, word(9), None),
        (34, "Remarks".into(), None),
    ]
}

fn rules_word(key: &str) -> String {
    let rules: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .unwrap();
    rules[key].as_str().unwrap().to_owned()
}

fn text(at: u32, value: impl Into<String>) -> (u32, Cell) {
    (at, Cell::Text(value.into()))
}

/// The sheet, its people's registration numbers given (made-up ones from the caller).
pub fn sheet(rrns: [&str; 2]) -> GridSheet {
    let restricted = restricted();
    let mut rows = vec![
        GridRow {
            index: 1,
            cells: vec![text(0, alias("company", 3)), text(3, COMPANY)],
        },
        GridRow {
            index: 2,
            cells: vec![text(0, alias("workplace", 1)), text(3, WORKPLACE)],
        },
        // A registration-number label left blank, and the pay groups' captions.
        GridRow {
            index: 3,
            cells: vec![
                text(0, format!("{} management no.", alias("workplace", 0))),
                text(24, restricted[4].clone()),
                text(30, "Deductions"),
            ],
        },
        GridRow {
            index: 4,
            cells: header().into_iter().map(|(at, h, _)| text(at, h)).collect(),
        },
    ];
    let people = [
        ("Max Kim", rrns[0], "010-1234-5678", "Assembly"),
        ("Ann Lee", rrns[1], "010-1234-0002", "Paint"),
    ];
    for (n, (name, rrn, phone, unit)) in people.into_iter().enumerate() {
        let n = n as u32;
        rows.push(GridRow {
            index: 5 + n,
            cells: vec![
                (0, Cell::Int(i64::from(n) + 1)),
                text(1, "Welder"),
                text(2, "Lead"),
                text(3, unit),
                text(4, HOMED[4].1),
                text(5, "A"),
                text(6, name),
                text(7, "Yes"),
                text(8, HOMED[0].1),
                text(9, HOMED[1].1),
                text(10, rrn),
                text(11, HOMED[2].1),
                text(12, "2020-03-02"),
                text(13, HOMED[3].1),
                text(15, phone),
                text(16, UNHOMED[0]),
                text(17, UNHOMED[1]),
                text(18, PAY[3]),
                text(HOLDER, UNHOMED[2]),
                (20, Cell::Int(8)),
                (21, Cell::Int(209)),
                (22, Cell::Int(10030)),
                (23, Cell::Int(10030)),
                (24, Cell::Int(120_000)),
                (25, Cell::Int(50_000)),
                (55, Cell::Float(0.0)),
                text(56, "#REF!"),
                text(57, "#N/A"),
            ],
        });
    }
    // Template rows: the running number and formula results under unlabelled columns.
    for n in 3..=10_u32 {
        rows.push(GridRow {
            index: 4 + n,
            cells: vec![
                (0, Cell::Int(i64::from(n))),
                (55, Cell::Float(0.0)),
                text(56, "#REF!"),
                text(57, "#N/A"),
            ],
        });
    }
    GridSheet {
        name: SHEET.into(),
        rows,
        hidden_columns: vec![7, 55, 56, 57],
    }
}
