// SPDX-License-Identifier: LicenseRef-Proprietary
//! The marker sheet against the importer's own readers: older and edited markers.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use super::super::tests::{headers, mapped, sheet};
use super::*;
use crate::import::detect::known_target;

#[test]
fn an_older_form_maps_by_key_and_an_edited_marker_is_no_marker() {
    let mut rows = marker_rows(false);
    rows[0][1] = "0".into();
    let sheets = vec![
        sheet("Employees", &[headers(false)]),
        sheet(MARKER_SHEET, &rows),
    ];
    let marker = read_marker(&sheets).unwrap();
    assert_eq!(marker.version, 0);
    assert!(marker.detect(&sheets[0]).is_some());
    // A key this release does not know, a duplicated key, or a stray row: detected like any sheet.
    for edit in [
        |r: &mut Vec<Vec<String>>| r[4][1] = "salary".into(),
        |r: &mut Vec<Vec<String>>| r[4][1] = "name".into(),
        |r: &mut Vec<Vec<String>>| r.push(vec!["note".into()]),
        // Two fields traded: each header would map to the other's field.
        |r: &mut Vec<Vec<String>>| {
            let name = r[3][1].clone();
            r[3][1] = std::mem::replace(&mut r[4][1], name);
        },
    ] {
        let mut rows = marker_rows(false);
        edit(&mut rows);
        let sheets = vec![
            sheet("Employees", &[headers(false)]),
            sheet(MARKER_SHEET, &rows),
        ];
        assert!(read_marker(&sheets).is_none_or(|m| m.detect(&sheets[0]).is_none()));
    }
}

#[test]
fn an_edited_marker_hides_no_sheet_but_the_forms_own() {
    let mut rows = marker_rows(false);
    rows[2].push("Payroll".into());
    let sheets = vec![
        sheet("Employees", &[headers(false)]),
        sheet(MARKER_SHEET, &rows),
    ];
    let marker = read_marker(&sheets).unwrap();
    assert!(marker.is_form_sheet("Instructions"));
    assert!(!marker.is_form_sheet("Payroll"));
}

#[test]
fn the_reason_column_fills_no_field_and_the_columns_after_it_map_by_key() {
    for ko in [false, true] {
        let rows = marker_rows_with_reason(ko);
        let header: Vec<String> = (rows.iter().filter(|r| r[0] == "column"))
            .map(|r| r[2].clone())
            .collect();
        assert_eq!(header[1..], headers(ko));
        let sheets = vec![
            sheet(&rows[1][1], std::slice::from_ref(&header)),
            sheet(MARKER_SHEET, &rows),
        ];
        let found = read_marker(&sheets).unwrap().detect(&sheets[0]);
        let Some(SheetDetection::Mapped { columns, .. }) = found else {
            panic!("the header was not read");
        };
        assert_eq!(
            (columns[0].label.as_str(), columns[0].target),
            (header[0].as_str(), None)
        );
        let targets: Vec<_> = columns[1..].iter().filter_map(|c| c.target).collect();
        let keys: Vec<_> = form_columns(ko).into_iter().map(|c| c.key).collect();
        assert_eq!(targets, keys);
        // Any other word there is somebody's own column: the sheet is read like any other.
        let mut other = header;
        other[0] = "Remarks of ours".into();
        assert!(
            read_marker(&sheets)
                .unwrap()
                .detect(&sheet(&rows[1][1], &[other]))
                .is_none()
        );
    }
}

/// The order the second form wrote its columns in, by key; the first had no legal entity.
const V2: [&str; 19] = [
    "name",
    "rrn",
    "id_type",
    "employee_number",
    "hire_date",
    "employment_status",
    "employment_type",
    "org_unit",
    "company",
    "workplace",
    "job",
    "position",
    "phone",
    "exit_date",
    "contract_end_date",
    "probation_end_date",
    "leave_start_date",
    "leave_type",
    "leave_return_date",
];

#[test]
fn a_form_written_in_an_earlier_order_still_maps_with_no_question() {
    let written: BTreeMap<_, _> = form_columns(false)
        .into_iter()
        .map(|c| (c.key, c.header))
        .collect();
    let v1: Vec<&str> = V2.into_iter().filter(|k| *k != "company").collect();
    for (version, keys) in [("2", V2.to_vec()), ("1", v1)] {
        // The first form did not mark the hire date required.
        let header = |k: &str| match (version, k) {
            ("1", "hire_date") => written[k].trim_end_matches(" *").to_owned(),
            _ => written[k].clone(),
        };
        let mut rows = marker_rows(false);
        rows[0][1] = version.into();
        rows.truncate(3);
        rows.extend(
            keys.iter()
                .map(|k| vec!["column".into(), (*k).into(), header(k)]),
        );
        let roster: Vec<String> = keys.iter().map(|k| header(k)).collect();
        let sheets = vec![sheet("Employees", &[roster]), sheet(MARKER_SHEET, &rows)];
        let got = mapped(read_marker(&sheets).unwrap().detect(&sheets[0]));
        let want: Vec<_> = keys
            .iter()
            .map(|k| (known_target(k), MappingSource::Form))
            .collect();
        assert_eq!(got, want, "version {version}");
    }
}
