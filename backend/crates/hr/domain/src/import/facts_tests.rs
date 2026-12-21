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

/// A value the reveal governs (home address, personal email) and free text (the note)
/// never become canonical import facts: their cells would sit in clear in the
/// append-only import staging. They are staged facts instead, restricted like a phone.
#[test]
fn reveal_governed_and_free_text_fields_are_not_import_facts() {
    for target in FACT_TARGETS {
        assert!(
            crate::profile::mask::RevealField::from_column(target).is_none(),
            "{target}"
        );
    }
    for kept_out in ["address", "personal_email", "register_note"] {
        assert!(!FACT_TARGETS.contains(&kept_out), "{kept_out}");
        assert!(label_target(kept_out).is_none(), "{kept_out}");
    }
}

/// The staged facts read like the record form reads them, and their headers are
/// restricted: only their own field takes them, and their cells never reach the stored row.
#[test]
fn staged_facts_read_like_the_record_and_are_restricted() {
    use crate::import::classification::{
        allowed_restricted_target, employee_import_column_classification,
    };
    assert_eq!(
        read_staged("personal_email", " Avery@Example.COM ").as_deref(),
        Some("Avery@example.com")
    );
    assert_eq!(read_staged("personal_email", "not an email"), None);
    let address: serde_json::Value =
        serde_json::from_str(&read_staged("address", "Seoul  Gangnam-gu Teheran-ro 1").unwrap())
            .unwrap();
    assert_eq!(
        address,
        serde_json::json!({"source": "MANUAL_UNVERIFIED", "road_addr_part1": "Seoul Gangnam-gu Teheran-ro 1",
                           "si_nm": "Seoul", "sgg_nm": "Gangnam-gu"})
    );
    assert_eq!(read_staged("address", "Somewhere without a district"), None);
    for zipped in [
        "(06236) Seoul Gangnam-gu Teheran-ro 1",
        "[135-080] Seoul Gangnam-gu Teheran-ro 1",
    ] {
        let read: serde_json::Value =
            serde_json::from_str(&read_staged("address", zipped).unwrap()).unwrap();
        assert_eq!(
            (&read["si_nm"], &read["road_addr_part1"]),
            (
                &serde_json::json!("Seoul"),
                &serde_json::json!("Seoul Gangnam-gu Teheran-ro 1")
            )
        );
    }
    assert_eq!(
        read_staged("register_note", " prefers nights ").as_deref(),
        Some("prefers nights")
    );
    assert_eq!(
        read_staged("register_note", &"x".repeat(501)),
        None,
        "held, never cut short"
    );
    assert_eq!(read_staged("nationality", "VN"), None, "not a staged fact");
    assert_eq!(
        read_staged("register_note", "ref 900101-1234567"),
        None,
        "a registration number"
    );
    for target in STAGED_FACTS {
        assert!(!FACT_TARGETS.contains(&target));
        assert_eq!(
            employee_import_column_classification(target, Some(target)),
            "restricted"
        );
        assert_eq!(allowed_restricted_target(target), Some(target));
    }
}

/// A column mapped to a staged fact shows no samples, whatever its header says.
#[test]
fn a_staged_fact_column_shows_no_samples() {
    use crate::import::samples::sample_text;
    for target in STAGED_FACTS {
        let shown = sample_text("Memo", Some(target), "Prefers nights").unwrap_or_default();
        assert!(!shown.contains("Prefers"), "{target}: {shown}");
    }
    assert_eq!(
        sample_text("Memo", None, "Prefers nights").as_deref(),
        Some("Prefers nights")
    );
}

/// Sejong has no city, county or district: its province stands for its district too, as the
/// record form keeps a manual address.
#[test]
fn a_sejong_address_reads_with_its_province_as_its_district() {
    let read: serde_json::Value =
        serde_json::from_str(&read_staged("address", "Sejong-si Hannuri-daero 2130").unwrap())
            .unwrap();
    assert_eq!(
        (&read["si_nm"], &read["sgg_nm"]),
        (
            &serde_json::json!("Sejong-si"),
            &serde_json::json!("Sejong-si")
        )
    );
    let sejong: String = [0xC138_u32, 0xC885, 0xD2B9, 0xBCC4, 0xC790, 0xCE58, 0xC2DC]
        .into_iter()
        .filter_map(char::from_u32)
        .collect();
    let read: serde_json::Value = serde_json::from_str(
        &read_staged("address", &format!("{sejong} Hannuri-daero 2130")).unwrap(),
    )
    .unwrap();
    assert_eq!(read["sgg_nm"], serde_json::json!(sejong));
    assert_eq!(
        read_staged("address", "Somewhere Hannuri-daero 2130"),
        None,
        "no district, not Sejong"
    );
    assert_eq!(
        read_staged("address", "Sejong-daero 209"),
        None,
        "a road named for Sejong is no province"
    );
}

/// The shared header rules' home-address headers (the web reads the same list) map to the
/// home address alone.
#[test]
fn the_home_address_headers_map_to_the_address_only() {
    let rules: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .unwrap();
    let aliases = rules["addressAliases"].as_array().unwrap();
    // The catalogue's own home-address headers beyond the key are the shared list, no more.
    let catalogue: Vec<&str> =
        crate::import::classification::employee_import_field_for_target("address")
            .unwrap()
            .aliases
            .iter()
            .copied()
            .filter(|alias| *alias != "address")
            .collect();
    assert_eq!(
        catalogue,
        aliases
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect::<Vec<_>>()
    );
    for alias in aliases {
        let alias = alias.as_str().unwrap();
        assert_eq!(
            crate::import::classification::restricted_header_target(alias),
            (true, Some("address")),
            "{alias}"
        );
    }
}

/// An emergency contact cell reads as one contact the employee has not confirmed: a name,
/// a relation in the roster's words (an unknown or missing word reads as OTHER) and a phone.
#[path = "facts_emergency_tests.rs"]
mod emergency;
