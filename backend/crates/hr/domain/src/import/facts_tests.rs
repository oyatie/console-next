// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use super::*;

fn catalogs() -> FactCatalogs {
    let mut countries = BTreeMap::new();
    for (code, en, terms) in [("KR", "South Korea", "ROK"), ("VN", "Vietnam", "")] {
        countries.extend(country_keys(code, "", en, terms));
    }
    FactCatalogs {
        countries,
        residence: BTreeSet::from(["E-9".to_owned(), "F-4".to_owned()]),
    }
}

#[test]
fn each_fact_cell_reads_into_the_form_the_correction_path_stores() {
    let c = catalogs();
    let read = |target: &str, raw: &str| read_fact(target, raw, &c);
    assert_eq!(read("nationality", "vn").as_deref(), Some("VN"));
    assert_eq!(read("nationality", " Viet nam ").as_deref(), Some("VN"));
    assert_eq!(read("nationality", "south korea").as_deref(), Some("KR"));
    assert_eq!(read("nationality", "rok").as_deref(), Some("KR"));
    assert_eq!(read("nationality", "Atlantis"), None);
    assert_eq!(read("residence_status", "e9").as_deref(), Some("E-9"));
    assert_eq!(
        read("residence_status", "E-7-1"),
        None,
        "not in force in the catalog"
    );
    assert_eq!(
        read("first_hire_date", "2015.3.2").as_deref(),
        Some("2015-03-02")
    );
    assert_eq!(read("leave_base_date", "not a day"), None);
    assert_eq!(
        read("leave_settlement_basis", "FISCAL_YEAR").as_deref(),
        Some("FISCAL_YEAR")
    );
    assert_eq!(
        read("work_arrangement", "rotation").as_deref(),
        Some("ROTATION")
    );
    assert_eq!(read("work_arrangement", "?"), None);
    let word = |target: &str, code: &str| RULES.fact_value_words[target][code][0].clone();
    let rotation = word("work_arrangement", "ROTATION");
    assert_eq!(
        read("work_arrangement", &format!("2{rotation}")).as_deref(),
        Some("ROTATION")
    );
    let both = format!("{rotation}/{}", word("work_arrangement", "FLEXIBLE"));
    assert_eq!(
        read("work_arrangement", &both),
        None,
        "two kinds in one cell is not a reading"
    );
    let fiscal = word("leave_settlement_basis", "FISCAL_YEAR");
    assert_eq!(
        read("leave_settlement_basis", &format!("{fiscal} ")).as_deref(),
        Some("FISCAL_YEAR")
    );
    assert_eq!(
        read("qualifications", "Forklift, Electrician\nForklift").as_deref(),
        Some("[\"Forklift\",\"Electrician\"]")
    );
    assert_eq!(
        read("register_note", " prefers nights ").as_deref(),
        Some("prefers nights")
    );
    assert_eq!(
        read("register_note", &"x".repeat(501)),
        None,
        "held, never cut short"
    );
    assert_eq!(read("name", "anything"), None, "not a fact target");
}

#[test]
fn a_row_keeps_what_it_can_read_and_names_the_rest() {
    let raw: BTreeMap<String, String> = [
        ("nationality", "VN"),
        ("residence_status", "Z-1"),
        ("first_hire_date", "2015-03-02"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let (facts, unread) = read_facts(&raw, &catalogs());
    assert_eq!(facts.get("nationality").map(String::as_str), Some("VN"));
    assert_eq!(
        facts.get("first_hire_date").map(String::as_str),
        Some("2015-03-02")
    );
    assert_eq!(unread, ["residence_status"]);
}

#[test]
fn facts_that_disagree_with_the_person_are_held() {
    let mut facts: BTreeMap<String, String> = [
        ("residence_status", "E-9"),
        ("first_hire_date", "2022-01-01"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let mut unread = Vec::new();
    let hire = time::macros::date!(2021 - 01 - 04);
    hold_inconsistent(&mut facts, &mut unread, (Some("KR"), None), Some(hire));
    assert!(facts.is_empty(), "{facts:?}");
    assert_eq!(unread, ["first_hire_date", "residence_status"]);
}

/// The web's column mapper reads the same labels: each fact label (and a qualification
/// label with a running number) maps to its field and is never a restricted header.
#[test]
fn every_fact_label_maps_to_its_field_and_is_kept() {
    use crate::import::classification::{
        employee_import_target_for_header, is_dropped_employee_import_header,
    };
    assert_eq!(RULES.field_labels.len(), FACT_TARGETS.len());
    for target in FACT_TARGETS {
        let label = &RULES.field_labels[target];
        assert_eq!(
            employee_import_target_for_header(label),
            Some(target),
            "{label}"
        );
        assert!(!is_dropped_employee_import_header(label), "{label}");
        assert_eq!(label_target(&format!(" {label} ")), Some(target));
    }
}

/// A personal email reads as the record keeps it; a home address typed on one line reads
/// as the record form's unverified address: the province first, then the district.
#[test]
fn an_email_and_a_one_line_address_read_like_the_record_form() {
    let c = catalogs();
    let read = |target: &str, raw: &str| read_fact(target, raw, &c);
    assert_eq!(
        read("personal_email", " Avery@Example.COM ").as_deref(),
        Some("Avery@example.com")
    );
    assert_eq!(read("personal_email", "not an email"), None);
    let address: serde_json::Value =
        serde_json::from_str(&read("address", "Seoul  Gangnam-gu Teheran-ro 1").unwrap()).unwrap();
    assert_eq!(
        address,
        serde_json::json!({
            "source": "MANUAL_UNVERIFIED", "road_addr_part1": "Seoul Gangnam-gu Teheran-ro 1",
            "si_nm": "Seoul", "sgg_nm": "Gangnam-gu",
        })
    );
    assert_eq!(read("address", "Somewhere without a district"), None);
}

/// A recorded residence status keeps a row's Korean nationality out: the person would
/// otherwise be a Korean national holding a residence status.
#[test]
fn a_nationality_that_leaves_a_recorded_status_without_one_is_held() {
    let mut facts: BTreeMap<String, String> = [("nationality".to_owned(), "KR".to_owned())].into();
    let mut unread = Vec::new();
    hold_inconsistent(&mut facts, &mut unread, (Some("VN"), Some("E-9")), None);
    assert!(facts.is_empty());
    assert_eq!(unread, ["nationality"]);
}

#[test]
fn an_address_on_file_is_the_same_when_its_road_address_is() {
    let verified =
        r#"{"road_addr_part1":"Seoul Gangnam-gu Teheran-ro 1","source":"JUSO","zip_no":"06236"}"#;
    let read =
        r#"{"road_addr_part1":"Seoul  Gangnam-gu Teheran-ro 1","source":"MANUAL_UNVERIFIED"}"#;
    assert!(same_fact("address", Some(&verified.to_owned()), read));
    assert!(!same_fact(
        "address",
        Some(&verified.to_owned()),
        r#"{"road_addr_part1":"Busan Haeundae-gu 2"}"#
    ));
    assert!(!same_fact("nationality", None, "VN"));
    assert!(same_fact("nationality", Some(&"VN".to_owned()), "VN"));
}
