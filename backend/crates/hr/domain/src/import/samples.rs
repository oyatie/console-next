// SPDX-License-Identifier: LicenseRef-Proprietary
//! A column's first values as the column editor shows them, in the preview
//! response only (never stored). A value shaped like a registration number, a
//! mobile number, an email or a long run of digits is masked in any column, and
//! so is every restricted, birth-date, address, email or account column, by its
//! target or by what its header implies; other text is shown as typed, cut short.

use super::classification::{
    employee_import_field_for_header, is_dropped_employee_import_header, is_location_header,
    is_restricted_employee_import_header,
};
use super::roster_cells::import_phone;
use super::rrn::is_rrn_value;
use crate::profile::mask::{self, RevealField};

/// Data rows below the header a column's samples are read from.
pub const SAMPLE_ROWS: usize = 3;
/// The longest sample shown; longer text is cut with an ellipsis.
const SAMPLE_CHARS: usize = 40;
const HIDDEN: &str = "••••";
/// Header words that make a column's samples hidden, beyond the import's restricted headers.
const HIDDEN_HEADERS: [&str; 7] = [
    "address",
    "email",
    "e-mail",
    "account",
    "bank",
    "이메일",
    "메일",
];
/// Header words that make a column's samples a birth-date mask.
const BIRTH_HEADERS: [&str; 4] = ["birth", "dob", "생년월일", "생일"];
/// Digits in a value made only of digits and separators that make it account-like (a date has 8).
const ACCOUNT_DIGITS: usize = 10;

/// An email address, or a number of [`ACCOUNT_DIGITS`] or more digits written with only
/// hyphens or spaces between them (an account, card or phone number).
fn personal_shape(text: &str) -> bool {
    let email = text
        .split_once('@')
        .is_some_and(|(user, host)| !user.is_empty() && host.contains('.'));
    let digits = text.chars().filter(char::is_ascii_digit).count();
    email
        || (digits >= ACCOUNT_DIGITS
            && text
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == ' '))
}

/// One cell as a sample, `None` when it is empty.
#[must_use]
pub fn sample_text(label: &str, target: Option<&str>, text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mobile = import_phone(text).filter(|e164| e164.starts_with("+8210"));
    // A column mapped to nothing, or to another field, keeps the masking its header implies.
    let implied = employee_import_field_for_header(label).map(|field| field.target);
    let is = |field: &str| target == Some(field) || implied == Some(field);
    let lower = label.to_lowercase();
    let header_says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    Some(if is("rrn") || is_rrn_value(text) {
        mask::rrn()
    } else if is("phone") || mobile.is_some() {
        RevealField::Phone.masked(mobile.as_deref().unwrap_or(text))
    } else if is("birth_date") || header_says(&BIRTH_HEADERS) {
        mask::birth().to_owned()
    } else if is("worksite_address")
        || is_dropped_employee_import_header(label)
        || is_restricted_employee_import_header(label)
        || is_location_header(label)
        || header_says(&HIDDEN_HEADERS)
        || personal_shape(text)
    {
        HIDDEN.to_owned()
    } else {
        match text.char_indices().nth(SAMPLE_CHARS) {
            Some((at, _)) => format!("{}…", &text[..at]),
            None => text.to_owned(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::sample_text;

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
            sample_text("Note", None, &"x".repeat(41)),
            Some(format!("{}…", "x".repeat(40)))
        );
    }

    #[test]
    fn address_birth_email_and_account_columns_are_masked_by_header_or_shape() {
        let hidden = Some("••••");
        for label in ["Address", "Home Address", "Email", "이메일", "Bank"] {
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
        // By shape, whatever the column: an email, an account number, a phone with no mobile prefix.
        assert_eq!(
            sample_text("Contact", None, "kim@example.test").as_deref(),
            hidden
        );
        assert_eq!(
            sample_text("Acct", None, "000-000000-00000").as_deref(),
            hidden
        );
        assert_eq!(
            sample_text("Note", None, "0000 0000 0000").as_deref(),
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
        ] {
            assert_eq!(
                sample_text("Joined", None, text).as_deref(),
                Some(text),
                "{text}"
            );
        }
    }
}
