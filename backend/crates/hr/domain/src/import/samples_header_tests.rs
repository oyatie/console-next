// SPDX-License-Identifier: LicenseRef-Proprietary
use unicode_normalization::UnicodeNormalization;

use super::{HEADERS, sample_text};
use crate::import::classification::employee_import_field_for_target;

const HIDDEN: Option<&str> = Some("••••");

#[test]
fn registration_and_birth_columns_show_their_masks() {
    assert_eq!(
        sample_text("Column", Some("rrn"), "Night").as_deref(),
        Some("••••••-•••••••")
    );
    assert_eq!(
        sample_text("Born", Some("birth_date"), "2000-01-01").as_deref(),
        Some("••••-••-••")
    );
    for label in ["Date of Birth", "DOB"]
        .into_iter()
        .chain(HEADERS.sample_birth_fragments.iter().map(String::as_str))
    {
        assert_eq!(
            sample_text(label, None, "1990-01-01").as_deref(),
            Some("••••-••-••"),
            "{label}"
        );
    }
    // A birth-date header masks its column whatever it is mapped to.
    assert_eq!(
        sample_text("Date of Birth", Some("hire_date"), "1990-01-01").as_deref(),
        Some("••••-••-••")
    );
}

/// A header written spaced, with punctuation, in full-width letters or in decomposed Hangul
/// reads as the same header.
fn spellings(word: &str) -> [String; 5] {
    let spaced = word.chars().map(String::from).collect::<Vec<_>>().join(" ");
    let full_width = word
        .chars()
        .map(|c| match c {
            '!'..='~' => char::from_u32(u32::from(c) + 0xFEE0).unwrap_or(c),
            c => c,
        })
        .collect();
    let punctuated = word.chars().map(String::from).collect::<Vec<_>>().join("-");
    [
        word.to_owned(),
        spaced,
        full_width,
        punctuated,
        word.nfd().collect(),
    ]
}

#[test]
fn a_header_is_read_the_same_however_it_is_written() {
    let restricted: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .unwrap();
    let korean = restricted["restrictedFragmentsKo"].as_array().unwrap();
    let hidden = [
        "Email",
        "E mail",
        "e_mail",
        "Passport",
        "Pass port",
        "Salary",
        "Addr",
        "Phone",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain(HEADERS.sample_hidden_fragments.iter().cloned())
    .chain(korean.iter().map(|word| word.as_str().unwrap().to_owned()));
    for word in hidden {
        for label in spellings(&word) {
            assert_eq!(
                sample_text(&label, None, "E-0001").as_deref(),
                HIDDEN,
                "{label}"
            );
        }
    }
    let birth = employee_import_field_for_target("birth_date").unwrap();
    for word in ["DOB", "Birth"]
        .into_iter()
        .chain(birth.aliases.iter().copied())
        .map(str::to_owned)
        .chain(HEADERS.sample_birth_fragments.iter().cloned())
    {
        for label in spellings(&word) {
            assert_eq!(
                sample_text(&label, None, "1990-01-01").as_deref(),
                Some("••••-••-••"),
                "{label}"
            );
        }
    }
    // Messages name a registration header by its place in the list: code scanning reads any text
    // built from the registration field as a sensitive value written to a log.
    let rrn = employee_import_field_for_target("rrn").unwrap();
    for (n, word) in rrn.aliases.iter().copied().chain(["RRN"]).enumerate() {
        for (form, label) in spellings(word).iter().enumerate() {
            assert_eq!(
                sample_text(label, None, "Night").as_deref(),
                Some("••••••-•••••••"),
                "registration header {n}, spelling {form}"
            );
        }
    }
}

#[test]
fn a_header_that_implies_personal_data_hides_its_column() {
    let phone = employee_import_field_for_target("phone").unwrap().aliases[0];
    for (label, target) in [
        ("salary", None),
        ("Salary", Some("employee_number")),
        ("Address", None),
        ("Home Address", None),
        ("Email", None),
        ("Bank", None),
        ("Addr", None),
        ("Residence", None),
        ("Passport No.", None),
        ("Passport", None),
        ("Account Holder", None),
        ("Account holder name", Some("name")),
        (phone, Some("employee_number")),
        ("Contact", Some("phone")),
    ]
    .into_iter()
    .chain(
        HEADERS
            .sample_hidden_fragments
            .iter()
            .map(|word| (word.as_str(), None)),
    ) {
        assert_eq!(
            sample_text(label, target, "E-0001").as_deref(),
            HIDDEN,
            "{label}"
        );
    }
}

/// A registration header with more after it (a part, a note) still hides its column.
#[test]
fn a_registration_header_with_a_suffix_hides_its_column() {
    // Named by its place in the list, not its text, as above.
    let rrn = employee_import_field_for_target("rrn").unwrap();
    for (n, alias) in rrn.aliases.iter().enumerate() {
        for label in [format!("{alias} (1)"), format!("{alias} front")] {
            for text in ["000000", "see file"] {
                let sample = sample_text(&label, None, text);
                assert_ne!(
                    sample.as_deref(),
                    Some(text),
                    "registration header {n} with a suffix"
                );
            }
        }
    }
}
