// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's column order across versions: each version's columns stay the start of
//! the next, and a form written in an earlier order still maps by key.

use super::*;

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

/// The order the third form wrote its columns in: the org columns in tree order.
const V3: [&str; 19] = [
    "name",
    "rrn",
    "id_type",
    "employee_number",
    "company",
    "workplace",
    "org_unit",
    "hire_date",
    "employment_status",
    "employment_type",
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
fn the_org_columns_follow_the_identity_columns_in_tree_order() {
    for ko in [false, true] {
        let keys: Vec<_> = form_columns(ko).into_iter().map(|c| c.key).collect();
        let identity = ["name", "rrn", "id_type", "employee_number"];
        assert_eq!(keys[..4], identity);
        assert_eq!(keys[4..7], ["company", "workplace", "org_unit"]);
    }
    assert_eq!(form_spec().version, 5);
}

/// The roster facts follow the third form's columns, in this order: what a third form
/// wrote stays the start of every later one.
const FACTS: [&str; 11] = [
    "nationality",
    "residence_status",
    "first_hire_date",
    "leave_base_date",
    "leave_settlement_basis",
    "work_arrangement",
    "qualifications",
    "severance_interim_date",
    "address",
    "personal_email",
    "register_note",
];

#[test]
fn the_roster_fact_columns_follow_the_third_forms_columns() {
    for ko in [false, true] {
        let columns = form_columns(ko);
        let keys: Vec<_> = columns.iter().map(|c| c.key).collect();
        assert_eq!(keys[..V3.len()], V3);
        assert_eq!(keys[V3.len()..], FACTS);
        let kinds: BTreeMap<_, _> = columns.iter().map(|c| (c.key, c.kind)).collect();
        for key in [
            "first_hire_date",
            "leave_base_date",
            "severance_interim_date",
        ] {
            assert_eq!(kinds[key], "date", "{key}");
        }
        for key in ["leave_settlement_basis", "work_arrangement"] {
            assert_eq!(kinds[key], "choice", "{key}");
        }
        assert!(
            columns
                .iter()
                .filter(|c| FACTS.contains(&c.key))
                .all(|c| !c.required)
        );
    }
}

#[test]
fn a_form_written_in_an_earlier_order_still_maps_with_no_question() {
    let written: BTreeMap<_, _> = form_columns(false)
        .into_iter()
        .map(|c| (c.key, c.header))
        .collect();
    let v1: Vec<&str> = V2.into_iter().filter(|k| *k != "company").collect();
    for (version, keys) in [("3", V3.to_vec()), ("2", V2.to_vec()), ("1", v1)] {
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
