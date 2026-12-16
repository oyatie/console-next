// SPDX-License-Identifier: LicenseRef-Proprietary
//! The embedded form against the importer's own readers (no workbook needed).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use super::*;
use crate::import::detect::detect;
use crate::import::grid::{Cell, GridRow};
use crate::import::normalize::{employment_type_code, leave_type_code, status_code};
use crate::profile::identity::parse_id_type_import;

fn row(index: u32, cells: &[String]) -> GridRow {
    GridRow {
        index,
        cells: cells
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.is_empty())
            .map(|(c, t)| (u32::try_from(c).unwrap(), Cell::Text(t.clone())))
            .collect(),
    }
}

fn sheet(name: &str, rows: &[Vec<String>]) -> GridSheet {
    GridSheet {
        hidden_columns: Vec::new(),
        name: name.into(),
        rows: rows
            .iter()
            .enumerate()
            .map(|(i, r)| row(u32::try_from(i).unwrap(), r))
            .collect(),
    }
}

fn headers(ko: bool) -> Vec<String> {
    form_columns(ko).into_iter().map(|c| c.header).collect()
}

fn workbook(ko: bool, roster_header: Vec<String>) -> Vec<GridSheet> {
    vec![
        sheet(form_spec().sheets.roster.get(ko), &[roster_header]),
        sheet(
            form_spec().sheets.instructions.get(ko),
            &[vec!["anything".into()]],
        ),
        sheet(MARKER_SHEET, &marker_rows(ko)),
    ]
}

fn mapped(detection: Option<SheetDetection>) -> Vec<(Option<&'static str>, MappingSource)> {
    match detection {
        Some(SheetDetection::Mapped { columns, .. }) => {
            columns.into_iter().map(|c| (c.target, c.source)).collect()
        }
        other => panic!("not mapped: {other:?}"),
    }
}

#[test]
fn the_form_names_catalogue_fields_and_requires_a_name_a_number_and_a_hire_date() {
    for ko in [false, true] {
        let columns = form_columns(ko);
        assert_eq!(
            columns.len(),
            form_spec().columns.len(),
            "every key is a field"
        );
        let required: Vec<_> = columns
            .iter()
            .filter(|c| c.required)
            .map(|c| c.key)
            .collect();
        assert_eq!(required, ["name", "rrn", "hire_date"]);
        assert!(
            columns
                .iter()
                .filter(|c| c.required)
                .all(|c| c.header.ends_with(" *"))
        );
        let kinds: BTreeMap<_, _> = columns.iter().map(|c| (c.key, c.kind)).collect();
        assert_eq!(
            (
                kinds["rrn"],
                kinds["hire_date"],
                kinds["org_unit"],
                kinds["workplace"]
            ),
            ("identity", "date", "unit", "workplace")
        );
        assert_eq!(
            (kinds["phone"], kinds["employment_status"]),
            ("phone", "choice")
        );
        // The legal entity has its own list, right before the workplace it scopes.
        let keys: Vec<_> = columns.iter().map(|c| c.key).collect();
        let at = keys.iter().position(|k| *k == "company").unwrap();
        assert_eq!((kinds["company"], keys[at + 1]), ("company", "workplace"));
    }
}

#[test]
fn every_list_value_is_read_as_its_code_without_a_question() {
    for ko in [false, true] {
        for column in form_columns(ko) {
            let spec = form_spec()
                .columns
                .iter()
                .find(|c| c.key == column.key)
                .unwrap();
            let codes = spec
                .options
                .iter()
                .flat_map(|o| &o.values)
                .map(|o| o.code.as_str());
            for (option, code) in column.options.iter().zip(codes) {
                // The Korean form's lists write Korean words, never a code.
                assert!(
                    !ko || !option.value.is_ascii(),
                    "{} {:?}",
                    column.key,
                    option.value
                );
                let read = match column.key {
                    "id_type" => parse_id_type_import(&option.value).map(|t| t.as_str().to_owned()),
                    "employment_status" => status_code(&option.value).map(str::to_owned),
                    "leave_type" => leave_type_code(&option.value).map(str::to_owned),
                    "employment_type" => employment_type_code(&option.value).map(str::to_owned),
                    "leave_settlement_basis" | "work_arrangement" => {
                        crate::import::facts::read_fact(
                            column.key,
                            &option.value,
                            &crate::import::facts::FactCatalogs::default(),
                        )
                    }
                    other => panic!("no reader for the list of {other}"),
                };
                assert_eq!(
                    read.as_deref(),
                    Some(code),
                    "{} {:?}",
                    column.key,
                    option.value
                );
                // The form's own word is exact: never matched "by name" and listed for review.
                assert_eq!(
                    form_option_code(column.key, &option.value),
                    Some(code),
                    "{} {:?}",
                    column.key,
                    option.value
                );
            }
        }
    }
}

#[test]
fn a_form_upload_maps_every_column_by_key_and_skips_its_own_sheets() {
    for ko in [false, true] {
        let sheets = workbook(ko, headers(ko));
        let marker = read_marker(&sheets).unwrap();
        assert_eq!(marker.version, form_spec().version);
        assert!(marker.is_form_sheet(form_spec().sheets.instructions.get(ko)));
        assert!(marker.is_form_sheet(MARKER_SHEET) && marker.is_form_sheet(LISTS_SHEET));
        assert!(!marker.is_form_sheet(&marker.roster));
        let keys: Vec<_> = form_columns(ko).iter().map(|c| Some(c.key)).collect();
        let got = mapped(marker.detect(&sheets[0]));
        assert_eq!(got.iter().map(|c| c.0).collect::<Vec<_>>(), keys);
        assert!(got.iter().all(|c| c.1 == MappingSource::Form));
        assert_eq!(marker.detect(&sheets[1]), None, "only the roster sheet");
    }
}

#[test]
fn a_changed_header_row_falls_back_to_suggestions() {
    let renamed = {
        let mut h = headers(true);
        h[3] = "Staff code".into();
        h
    };
    let reordered = {
        let mut h = headers(true);
        h.swap(0, 1);
        h
    };
    let removed = headers(true)[1..].to_vec();
    let added = [headers(true), vec!["Notes".into()]].concat();
    for header in [renamed, reordered, removed, added] {
        let sheets = workbook(true, header);
        assert_eq!(read_marker(&sheets).unwrap().detect(&sheets[0]), None);
    }
    // Without the exact header, the form's own labels are still suggested, never kept unasked.
    let mut without_number = headers(true);
    without_number.remove(3);
    let sheets = workbook(true, without_number);
    let detected = mapped(Some(detect(&sheets[0], &BTreeMap::new(), None).unwrap()));
    assert!(
        detected
            .iter()
            .all(|c| c.0.is_some() && c.1 == MappingSource::Catalog)
    );
}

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
fn the_forms_own_labels_name_their_fields() {
    for ko in [false, true] {
        for column in form_columns(ko) {
            assert_eq!(form_target_for_header(&column.header), Some(column.key));
            assert_eq!(form_target_for_header(&column.label), Some(column.key));
        }
    }
    assert_eq!(form_target_for_header("*"), None);
    assert_eq!(form_target_for_header("Notes"), None);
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

#[path = "form_order_tests.rs"]
mod order;
