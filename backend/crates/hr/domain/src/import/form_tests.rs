// SPDX-License-Identifier: LicenseRef-Proprietary
//! The embedded form against the importer's own readers (no workbook needed).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use super::*;
use crate::import::detect::{MappingSource, SheetDetection, detect};
use crate::import::grid::{Cell, GridRow, GridSheet};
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

pub(super) fn sheet(name: &str, rows: &[Vec<String>]) -> GridSheet {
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

pub(super) fn headers(ko: bool) -> Vec<String> {
    form_columns(ko).into_iter().map(|c| c.header).collect()
}

fn workbook(ko: bool, roster_header: Vec<String>) -> Vec<GridSheet> {
    vec![
        sheet(form_spec().sheets.roster.get(ko), &[roster_header]),
        sheet(
            form_spec().sheets.instructions.get(ko),
            &[vec!["anything".into()]],
        ),
        example(ko, form_spec().sheets.example.get(ko)),
        sheet(MARKER_SHEET, &marker_rows(ko)),
    ]
}

/// The example sheet as the form writes it, under `name`.
fn example(ko: bool, name: &str) -> GridSheet {
    let title = vec![form_spec().example.title.get(ko).to_owned()];
    sheet(name, &[vec![title, headers(ko)], example_rows(ko)].concat())
}

pub(super) fn mapped(
    detection: Option<SheetDetection>,
) -> Vec<(Option<&'static str>, MappingSource)> {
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
        assert!(marker.is_form_sheet(form_spec().sheets.example.get(ko)));
        assert!(!marker.is_form_sheet(&marker.roster));
        assert!(!is_our_own_sheet(&sheets[0]));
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

/// Labels an earlier form wrote, as `(field key, label)`.
fn former_labels() -> Vec<(&'static str, &'static str)> {
    (form_spec().columns.iter())
        .flat_map(|c| (c.formerly.iter()).map(|l| (c.key.as_str(), l.as_str())))
        .collect()
}

#[test]
fn a_form_downloaded_before_a_label_was_renamed_still_maps_by_key() {
    let renamed: Vec<_> = former_labels().into_iter().map(|(key, _)| key).collect();
    assert_eq!(renamed, ["workplace", "position", "residence_status"]);
    for (key, old) in former_labels() {
        assert_eq!(form_target_for_header(old), Some(key));
        // A client's own file, with no marker, is suggested the same column.
        let suggested = super::super::classification::employee_import_target_for_header(old);
        assert_eq!(suggested, Some(key));
        for ko in [false, true] {
            let mut header = headers(ko);
            let at = (form_columns(ko).iter()).position(|c| c.key == key);
            header[at.unwrap()] = old.to_owned();
            let mut rows = marker_rows(ko);
            let written = rows
                .iter_mut()
                .find(|r| r[0] == "column" && r[1] == key)
                .unwrap();
            written[2] = old.to_owned();
            let roster = form_spec().sheets.roster.get(ko);
            let sheets = vec![sheet(roster, &[header]), sheet(MARKER_SHEET, &rows)];
            assert!(
                read_marker(&sheets).unwrap().detect(&sheets[0]).is_some(),
                "{key}"
            );
        }
    }
}

#[test]
fn the_example_and_the_guide_are_never_a_roster_whatever_their_sheet_is_called() {
    for ko in [false, true] {
        // Renamed, even to the roster's own name, in a workbook whose marker is gone.
        for name in ["Sheet3", form_spec().sheets.roster.get(ko)] {
            assert!(is_our_own_sheet(&example(ko, name)), "{name}");
        }
        let title = vec![form_spec().guide.title.get(ko).to_owned()];
        assert!(is_our_own_sheet(&sheet("Sheet2", &[title, headers(ko)])));
        // Empty rows and cells left above the title change nothing.
        let mut moved = example(ko, "Sheet3");
        moved.rows.insert(0, row(0, &[" ".into()]));
        assert!(is_our_own_sheet(&moved));
        // The same people without the title are a sheet like any other: it is asked about.
        let mut untitled = example(ko, "Sheet3");
        untitled.rows.remove(0);
        assert!(!is_our_own_sheet(&untitled));
    }
    assert!(!is_our_own_sheet(&sheet("Sheet1", &[])));
}

#[test]
fn the_rules_on_people_already_recorded_name_columns_by_the_labels_they_have() {
    let rules = &form_spec().guide.rules;
    for ko in [false, true] {
        let columns = form_columns(ko);
        // What is written, what is written until go-live, and what is only listed.
        for keys in [
            &["job", "phone", "nationality", "register_note"][..],
            &["position", "contract_end_date", "probation_end_date"],
            &[
                "company",
                "workplace",
                "org_unit",
                "employment_type",
                "leave_start_date",
                "exit_date",
            ],
        ] {
            let labels: Vec<_> = (keys.iter())
                .map(|key| {
                    columns
                        .iter()
                        .find(|c| c.key == *key)
                        .unwrap()
                        .label
                        .to_lowercase()
                })
                .collect();
            let says = |rule: &&Text| {
                let rule = rule.get(ko).to_lowercase();
                labels.iter().all(|label| rule.contains(label.as_str()))
            };
            assert_eq!(rules.iter().filter(says).count(), 1, "{labels:?}");
        }
    }
}

#[test]
fn every_column_has_an_example_and_no_example_person_has_a_real_number() {
    use crate::import::rrn_value::Rrn;
    let columns = form_columns(true);
    for person in &form_spec().example.people {
        for key in person.keys() {
            assert!(columns.iter().any(|c| c.key == key), "{key}");
        }
    }
    for ko in [false, true] {
        let rows = example_rows(ko);
        for (at, column) in columns.iter().enumerate() {
            assert!(rows.iter().any(|r| !r[at].is_empty()), "{}", column.key);
        }
        let rrn = columns.iter().position(|c| c.key == "rrn").unwrap();
        for person in &rows {
            // Thirteen digits, so it shows how one is written, on a day that does not exist.
            let digits = person[rrn].chars().filter(char::is_ascii_digit).count();
            assert_eq!((digits, Rrn::parse(&person[rrn]).is_err()), (13, true));
        }
        // The situations the example is there to show.
        let of = |key: &str| {
            let at = columns.iter().position(|c| c.key == key).unwrap();
            (rows.iter()).map(|r| r[at].clone()).collect::<Vec<_>>()
        };
        let status: Vec<_> = of("employment_status")
            .iter()
            .map(|s| status_code(s).unwrap())
            .collect();
        assert_eq!(status, ["ACTIVE", "ACTIVE", "ON_LEAVE", "EXITED", "ACTIVE"]);
        assert!(of("residence_status").iter().any(|s| s == "E-9"));
        assert!(of("org_unit").iter().any(|unit| unit.contains(" > ")));
    }
}

#[path = "form_order_tests.rs"]
mod order;
