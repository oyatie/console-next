// SPDX-License-Identifier: LicenseRef-Proprietary
//! Value-shape suggestions over synthetic columns. Every registration number
//! here is generated: a made-up birth date and serial with its check digit.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use super::*;
use crate::import::detect::tests::sheet;
use crate::import::detect::{SheetDetection, detect};

/// A synthetic number whose 13th digit is the check digit (or, `valid: false`, any other digit).
fn registration(birth: &str, seventh: u32, serial: u32, valid: bool) -> String {
    let body = format!("{birth}{seventh}{serial:05}");
    const WEIGHTS: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let sum: u32 = body
        .bytes()
        .zip(WEIGHTS)
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    let base = (11 - sum % 11) % 10;
    let check = if seventh >= 5 { (base + 2) % 10 } else { base };
    let digit = if valid { check } else { (check + 3) % 10 };
    format!("{}-{}{digit}", &body[..6], &body[6..])
}

fn plans(rows: &[&[&str]]) -> Vec<(String, Option<&'static str>, MappingSource)> {
    plans_with(rows, &BTreeMap::new())
}

fn plans_with(
    rows: &[&[&str]],
    memory: &BTreeMap<String, Option<String>>,
) -> Vec<(String, Option<&'static str>, MappingSource)> {
    match detect(&sheet("s", rows), memory, None).unwrap() {
        SheetDetection::Mapped { columns, .. } => columns
            .into_iter()
            .map(|c| (c.label, c.target, c.source))
            .collect(),
        other => panic!("not mapped: {other:?}"),
    }
}

#[test]
fn a_column_of_checked_registration_or_mobile_numbers_is_suggested_by_its_values() {
    let (a, b) = (
        registration("900101", 1, 1234, true),
        registration("850315", 6, 2345, true),
    );
    let columns = plans(&[
        &["Name", "Ref", "", "Other"],
        &["Test One", &a, "010-1234-5678", "x"],
        &["Test Two", &b, "01098765432", "y"],
    ]);
    assert_eq!(
        columns,
        [
            ("Name".into(), Some("name"), MappingSource::Catalog),
            ("Ref".into(), Some("rrn"), MappingSource::Values),
            (String::new(), Some("phone"), MappingSource::Values),
            ("Other".into(), None, MappingSource::Catalog),
        ]
    );
}

#[test]
fn thirteen_digits_that_fail_the_check_digit_are_not_suggested() {
    let wrong: Vec<String> = (0..5)
        .map(|n| registration("900101", 1, 1000 + n, false))
        .collect();
    let rows: Vec<Vec<&str>> = std::iter::once(vec!["Name", "Ref"])
        .chain(wrong.iter().map(|v| vec!["Test", v.as_str()]))
        .collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    assert_eq!(
        plans(&rows)[1],
        ("Ref".into(), None, MappingSource::Catalog)
    );
    // One stray value is enough to leave the column for a person to map.
    let good = registration("900101", 1, 1, true);
    let columns = plans(&[&["Name", "Ref"], &["A", &good], &["B", "TBD"]]);
    assert_eq!(columns[1].1, None);
}

#[test]
fn values_never_override_a_header_an_exclusion_or_a_taken_target() {
    let a = registration("900101", 2, 4321, true);
    // The header already names the target: a second column of the same shape stays unmapped.
    let columns = plans(&[
        &["Name", "Resident registration no.", "Misc"],
        &["Test", &a, &a],
    ]);
    assert_eq!(
        columns.iter().map(|c| c.1).collect::<Vec<_>>(),
        [Some("name"), Some("rrn"), None]
    );
    // A column the tenant chose not to import stays out.
    let memory = BTreeMap::from([(crate::import::detect::memory_key("Ref"), None)]);
    let columns = plans_with(&[&["Name", "Ref"], &["Test", &a]], &memory);
    assert_eq!(columns[1], ("Ref".into(), None, MappingSource::Remembered));
}

#[test]
fn shape_target_reads_only_whole_columns() {
    assert_eq!(shape_target(&[]), None);
    assert_eq!(
        shape_target(&["02-123-4567".into()]),
        None,
        "a landline is not a mobile"
    );
    assert_eq!(
        shape_target(&["2024-03-04".into()]),
        None,
        "a date names no one field"
    );
    assert_eq!(
        shape_target(&[registration("010203", 3, 77, true)]),
        Some("rrn")
    );
}

#[test]
fn a_column_with_values_and_no_header_is_listed_under_its_letter_and_stays_once_confirmed() {
    let grid = sheet(
        "s",
        &[
            &["Name", "", "Memo", ""],
            &["Test One", "#REF!", "x", ""],
            &["Test Two", "0", "y", ""],
        ],
    );
    let SheetDetection::Mapped {
        header_row,
        columns,
    } = detect(&grid, &BTreeMap::new(), None).unwrap()
    else {
        panic!("not mapped");
    };
    let listed = |columns: &[crate::import::detect::ColumnPlan]| {
        columns
            .iter()
            .map(|c| (c.column, c.label.clone(), c.target))
            .collect::<Vec<_>>()
    };
    // Column D holds nothing at all and stays out.
    assert_eq!(
        listed(&columns),
        [
            (0, "Name".into(), Some("name")),
            (1, String::new(), None),
            (2, "Memo".into(), None),
        ]
    );
    let request = crate::import::detect::SheetMappingRequest {
        two_digit_year_base: None,
        exit_day: Default::default(),
        header_row: Some(header_row + 1),
        columns: [("A", Some("name")), ("B", None), ("C", None)]
            .into_iter()
            .map(|(letter, target)| (letter.to_owned(), target.map(str::to_owned)))
            .collect(),
        skip: None,
    };
    let SheetDetection::Mapped { columns, .. } =
        detect(&grid, &BTreeMap::new(), Some(&request)).unwrap()
    else {
        panic!("not mapped");
    };
    assert_eq!(
        listed(&columns),
        [
            (0, "Name".into(), Some("name")),
            (1, String::new(), None),
            (2, "Memo".into(), None),
        ]
    );
}

#[test]
fn a_registration_number_header_never_takes_a_column_of_personal_numbers() {
    let citizen = registration("900101", 1, 2345, true);
    let alien = registration("850315", 6, 1234, true);
    let wrong = registration("850315", 6, 1234, false);
    let dotted = citizen.replace('-', ".");
    for alias in crate::import::classification::target_header_aliases("company_brn") {
        // Every value a number the import would seal: the registration number is offered, for a person.
        let columns = plans(&[&["Name", alias], &["One", &citizen], &["Two", &alien]]);
        assert_eq!(
            columns[1],
            (alias.to_string(), Some("rrn"), MappingSource::Values),
            "{alias}"
        );
        // Personal-number-shaped but not one the import would seal: left for a person to map.
        for odd in [&wrong, &dotted] {
            let columns = plans(&[&["Name", alias], &["One", &citizen], &["Two", odd]]);
            assert_eq!(
                columns[1],
                (alias.to_string(), None, MappingSource::Catalog),
                "{alias} {odd}"
            );
        }
        // A business registration number stays the business registration number.
        let columns = plans(&[&["Name", alias], &["One", "000-00-00001"]]);
        assert_eq!(
            columns[1],
            (
                alias.to_string(),
                Some("company_brn"),
                MappingSource::Catalog
            )
        );
    }
}

#[test]
fn a_remembered_or_partly_mapped_ordinary_column_holding_ids_waits_for_a_person() {
    let alien = registration("850315", 6, 1234, true);
    let memory = BTreeMap::from([(
        crate::import::detect::memory_key("Ref"),
        Some("position".to_owned()),
    )]);
    // The number is in the 30th row, past any sample.
    let mut rows: Vec<[&str; 2]> = vec![["Name", "Ref"]];
    rows.extend(std::iter::repeat_n(["Test", "Synthetic title"], 29));
    rows.push(["Test", &alien]);
    let rows: Vec<&[&str]> = rows.iter().map(|r| r.as_slice()).collect();
    assert_eq!(
        plans_with(&rows, &memory)[1],
        ("Ref".into(), None, MappingSource::Catalog)
    );
    // A person's mapping of the header and the name only leaves the other column to detection.
    let operator = crate::import::detect::SheetMappingRequest {
        header_row: Some(1),
        columns: BTreeMap::from([("A".to_owned(), Some("name".to_owned()))]),
        ..Default::default()
    };
    let only = [["Name", "Ref"], ["Test", alien.as_str()]];
    let only: Vec<&[&str]> = only.iter().map(|r| r.as_slice()).collect();
    let SheetDetection::Mapped { columns, .. } =
        detect(&sheet("s", &only), &memory, Some(&operator)).unwrap()
    else {
        panic!("not mapped");
    };
    assert_eq!(
        (columns[1].target, columns[1].source),
        (Some("rrn"), MappingSource::Values)
    );
}
