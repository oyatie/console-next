// SPDX-License-Identifier: LicenseRef-Proprietary
//! A column's first values as the column editor shows them, in the preview
//! response only (never stored). Each cell is read in its NFKC form. A value
//! shaped like a registration, phone, account or passport number, or holding an
//! at sign, is masked in any column, and so is every phone, restricted,
//! birth-date, address, email or account column, by its target or by what its
//! header implies. A value its mapped target reads as its own format passes the
//! shape checks; shown text is as typed, cut short.

use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

use super::cells::parse_import_date;
use super::classification::{
    employee_import_field_for_header, employee_import_field_for_target,
    is_dropped_employee_import_header, is_location_header, is_restricted_employee_import_header,
};
use super::fields::ValueType;
use super::roster_cells::import_phone;
use super::rrn::is_rrn_value;
use crate::profile::mask;

/// Data rows below the header a column's samples are read from.
pub const SAMPLE_ROWS: usize = 3;
/// The longest sample shown; longer text is cut with an ellipsis.
const SAMPLE_CHARS: usize = 40;
const HIDDEN: &str = "••••";
/// Header words that mask a column's samples beyond the import's restricted headers, in the
/// import's shared header rules: hidden, or shown as a birth date.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SampleHeaders {
    sample_hidden_fragments: Vec<String>,
    sample_birth_fragments: Vec<String>,
}

static HEADERS: LazyLock<SampleHeaders> = LazyLock::new(|| {
    // A corrupt built-in rule file must fail closed; the tests below read it.
    #[expect(clippy::expect_used)]
    serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .expect("embedded import header rules must hold the sample header words")
});
/// Digits in one run of digits and separators that make it a phone, account, card or
/// registration number (the shortest landline has 9; a date has 8).
const NUMBER_DIGITS: usize = 9;
/// Digits of a registration number, its masked digits counted.
const RRN_DIGITS: usize = 13;

/// Characters that stand for a hidden digit.
const MASKS: &str = "*\u{2022}\u{25cf}";

/// The most digits in one run of the text: digits and mask characters, with only separators
/// between them.
fn longest_run(text: &str) -> usize {
    let (mut run, mut longest) = (0, 0);
    for c in text.chars() {
        // An x masks a digit only after one: `Max` starts no run.
        if c.is_ascii_digit() || MASKS.contains(c) || (run > 0 && "xX".contains(c)) {
            run += 1;
            longest = longest.max(run);
        } else if !" -.()+/_~\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2015}\u{2212}".contains(c) {
            run = 0;
        }
    }
    longest
}

/// One or two letters then seven to nine digits, as a word of its own (a passport number).
fn passport_shaped(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len()).any(|at| {
        let letters = chars[at..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .count();
        let digits = chars[at + letters..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        (at == 0 || !chars[at - 1].is_alphanumeric())
            && (1..=2).contains(&letters)
            && (7..=9).contains(&digits)
            && chars
                .get(at + letters + digits)
                .is_none_or(|c| !c.is_alphanumeric())
    })
}

/// A value its mapped target reads as its own: an employee number that is no registration
/// or phone number, a business registration number written 3-2-5, a date (with a time) of a dated
/// field.
fn own_format(target: Option<&str>, text: &str) -> bool {
    match target {
        Some("employee_number") => {
            !is_rrn_value(text)
                && longest_run(text) < RRN_DIGITS
                // A bare number reads as a landline that lost its 0; only a mobile or a number
                // written as a phone counts as one here.
                && !import_phone(text).is_some_and(|e164| {
                    e164.starts_with("+8210") || text.starts_with(['0', '+'])
                })
                && !text.contains('@')
                && !text.contains(|c| MASKS.contains(c))
        }
        Some("company_brn") => {
            let parts: Vec<&str> = text.split('-').collect();
            parts.iter().map(|part| part.len()).eq([3, 2, 5])
                && parts
                    .iter()
                    .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
        }
        None => false,
        Some(target) => {
            employee_import_field_for_target(target)
                .is_some_and(|field| field.value_type == ValueType::Date)
                && {
                    let (date, time) = text.split_once([' ', 'T']).unwrap_or((text, ""));
                    parse_import_date(date).is_some() && clock(time.trim())
                }
        }
    }
}

/// Empty, or a time of day: `9:30`, `09:30` or `09:30:00`.
fn clock(time: &str) -> bool {
    let parts: Vec<&str> = time.split(':').collect();
    time.is_empty()
        || ((2..=3).contains(&parts.len())
            && parts.iter().enumerate().all(|(at, part)| {
                (if at == 0 { 1..=2 } else { 2..=2 }).contains(&part.len())
                    && part.bytes().all(|b| b.is_ascii_digit())
            }))
}

/// One cell as a sample, `None` when it is empty.
#[must_use]
pub fn sample_text(label: &str, target: Option<&str>, text: &str) -> Option<String> {
    let typed = text.trim();
    if typed.is_empty() {
        return None;
    }
    // Checked in its NFKC form, so full-width digits, separators and at signs fold.
    let folded: String = typed.nfkc().collect();
    let text = folded.as_str();
    // A column mapped to nothing, or to another field, keeps the masking its header implies.
    let implied = employee_import_field_for_header(label).map(|field| field.target);
    let is = |field: &str| target == Some(field) || implied == Some(field);
    let lower = label.to_lowercase();
    let header_says = |words: &[String]| words.iter().any(|word| lower.contains(word.as_str()));
    let personal_shape =
        longest_run(text) >= NUMBER_DIGITS || passport_shaped(text) || text.contains('@');
    Some(if is("rrn") || is_rrn_value(text) {
        mask::rrn()
    } else if is("birth_date") || header_says(&HEADERS.sample_birth_fragments) {
        mask::birth().to_owned()
    } else if is("phone")
        || is("worksite_address")
        || is_dropped_employee_import_header(label)
        || is_restricted_employee_import_header(label)
        || is_location_header(label)
        || header_says(&HEADERS.sample_hidden_fragments)
        // The value's own format answers its shape; the header's word still masks it.
        || (personal_shape && !own_format(target, text))
    {
        HIDDEN.to_owned()
    } else {
        shown(typed)
    })
}

/// The text as typed, cut at [`SAMPLE_CHARS`].
fn shown(text: &str) -> String {
    match text.char_indices().nth(SAMPLE_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{HEADERS, sample_text};

    #[test]
    fn restricted_and_dated_columns_are_masked_and_long_text_is_cut() {
        assert_eq!(sample_text("Shift", None, "  "), None);
        assert_eq!(
            sample_text("Shift", None, " Night ").as_deref(),
            Some("Night")
        );
        assert_eq!(
            sample_text("salary", None, "Night").as_deref(),
            Some("••••")
        );
        assert_eq!(
            sample_text("Born", Some("birth_date"), "2000-01-01").as_deref(),
            Some("••••-••-••")
        );
        assert_eq!(
            sample_text("Contact", Some("phone"), "1").as_deref(),
            Some("••••")
        );
        // A registration number typed as a number loses its leading zero: still masked, in any column.
        assert_eq!(
            sample_text("Note", None, "101013456789").as_deref(),
            Some("••••••-•••••••")
        );
        assert_eq!(
            sample_text("Note", None, &"y".repeat(41)),
            Some(format!("{}…", "y".repeat(40)))
        );
    }

    #[test]
    fn folded_split_masked_passport_and_email_shapes_are_hidden_in_any_column() {
        let hidden = Some("••••");
        for text in [
            // Full-width digits, separators and at sign fold to their plain forms first.
            "\u{ff10}\u{ff12}\u{ff0d}\u{ff10}\u{ff10}\u{ff10}\u{ff0d}\u{ff10}\u{ff10}\u{ff10}\u{ff10}",
            "kim\u{ff20}example.test",
            // A registration number split by a slash, an underscore or a tilde, or part-masked.
            "000000/0000000",
            "000000_0000000",
            "000000~0000000",
            "000000-0******",
            "000000-0XXXXXX",
            "000000\u{2013}0000000",
            "02\u{2212}000\u{2212}0000",
            // A passport number: one or two letters, then seven to nine digits.
            "M00000000",
            "AB0000000",
            "Passport M00000000 on file",
            // Any at sign: spaces around it, or a host without a dot.
            "kim @ example.test",
            "kim@localhost",
            // A phone, mapped or not, is hidden whole.
            "010-1234-5678",
        ] {
            assert_eq!(sample_text("Note", None, text).as_deref(), hidden, "{text}");
        }
        assert_eq!(
            sample_text("Contact", Some("phone"), "010-1234-5678").as_deref(),
            hidden
        );
        for label in ["Addr", "Residence"] {
            assert_eq!(
                sample_text(label, None, "Synthetic text").as_deref(),
                hidden,
                "{label}"
            );
        }
        for label in HEADERS.sample_birth_fragments.iter().map(String::as_str) {
            assert_eq!(
                sample_text(label, None, "1990-01-01").as_deref(),
                Some("••••-••-••"),
                "{label}"
            );
        }
    }

    #[test]
    fn a_value_in_its_mapped_targets_own_format_is_shown() {
        for (target, text) in [
            ("employee_number", "2024000123"),
            ("employee_number", "M00000000"),
            ("company_brn", "000-00-00000"),
            ("hire_date", "2024-03-04 09:30"),
            ("hire_date", "2024-03-04 09:30:00"),
        ] {
            assert_eq!(
                sample_text("Column", Some(target), text).as_deref(),
                Some(text),
                "{target} {text}"
            );
        }
        // A registration or phone number in the employee number column stays masked.
        assert_eq!(
            sample_text("Column", Some("employee_number"), "010-1234-5678").as_deref(),
            Some("••••")
        );
        assert_eq!(
            sample_text("Column", Some("employee_number"), "1012345678").as_deref(),
            Some("••••")
        );
        assert_eq!(
            sample_text("Column", Some("employee_number"), "000000-0******").as_deref(),
            Some("••••")
        );
        assert_ne!(
            sample_text("Column", Some("employee_number"), "101013456789").as_deref(),
            Some("101013456789")
        );
        // A header that masks its column still does, whatever the column is mapped to.
        assert_eq!(
            sample_text("Salary", Some("employee_number"), "3500000").as_deref(),
            Some("••••")
        );
        assert_eq!(
            sample_text("Date of Birth", Some("hire_date"), "1990-01-01").as_deref(),
            Some("••••-••-••")
        );
        // Not in the target's format: the shape check still applies.
        for (target, text) in [
            ("hire_date", "2024-03-04 01012345678"),
            ("employee_number", "000000-0****"),
        ] {
            assert_eq!(
                sample_text("Column", Some(target), text).as_deref(),
                Some("••••"),
                "{target} {text}"
            );
        }
        assert_eq!(
            sample_text("Column", Some("company_brn"), "000-000000-00000").as_deref(),
            Some("••••")
        );
        assert_eq!(
            sample_text("Column", Some("birth_date"), "1990-01-01 09:30").as_deref(),
            Some("••••-••-••")
        );
    }

    #[test]
    fn address_birth_email_and_account_columns_are_masked_by_header_or_shape() {
        let hidden = Some("••••");
        let words = HEADERS.sample_hidden_fragments.iter().map(String::as_str);
        for label in ["Address", "Home Address", "Email", "Bank"]
            .into_iter()
            .chain(words)
        {
            assert_eq!(
                sample_text(label, None, "Synthetic text").as_deref(),
                hidden,
                "{label}"
            );
        }
        // Date of Birth mapped to nothing keeps its birth-date mask.
        assert_eq!(
            sample_text("Date of Birth", None, "1990-01-01").as_deref(),
            Some("••••-••-••")
        );
        assert_eq!(
            sample_text("DOB", None, "1990-01-01").as_deref(),
            Some("••••-••-••")
        );
        // By shape, whatever the column and wherever in the cell: an email, an account or
        // card number, a landline.
        for text in [
            "kim@example.test",
            "Write to kim@example.test today",
            "000-000000-00000",
            "Bank 000-000000-00000",
            "0000 0000 0000",
            "02-000-0000",
            "(02) 000-0000",
            "+82-2-000-0000",
            "Call 02-000-0000 after six",
        ] {
            assert_eq!(sample_text("Note", None, text).as_deref(), hidden, "{text}");
        }
        assert_eq!(
            sample_text("Acct", None, "000-000000-00000").as_deref(),
            hidden
        );
        // Dates, amounts, short codes and plain text are still shown as typed.
        for text in [
            "2024-03-04",
            "98.03.02",
            "10030",
            "1,000,000",
            "E-0001",
            "Night shift",
            "Max 2024-03-04",
        ] {
            assert_eq!(
                sample_text("Joined", None, text).as_deref(),
                Some(text),
                "{text}"
            );
        }
    }
}
