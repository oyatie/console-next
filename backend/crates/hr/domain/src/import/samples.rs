// SPDX-License-Identifier: LicenseRef-Proprietary
//! A column's first values as the column editor shows them, in the preview
//! response only (never stored). A registration-number or birth-date column
//! shows its mask, and a cell is hidden when its header is on the personal list,
//! it is longer than [`MAX_CHARS`], or it holds an at sign. Otherwise, read in its
//! NFKC form, a cell with fewer than [`DIGITS`] digits (mask characters counted)
//! is shown, free text under an unrecognised header included; one with more is
//! shown only when it is whole a date, a date with a time of day, a range of two
//! dates, a thousands-grouped amount or its mapped target's own format. Shown
//! text is as typed, cut short.

use std::ops::RangeInclusive;
use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

use super::cells::parse_import_date;
use super::classification::{
    employee_import_field_for_header, is_dropped_employee_import_header, is_location_header,
    is_restricted_employee_import_header,
};
use crate::profile::mask;

/// Data rows below the header a column's samples are read from.
pub const SAMPLE_ROWS: usize = 3;
/// The longest sample shown; longer text is cut with an ellipsis.
const SAMPLE_CHARS: usize = 40;
const HIDDEN: &str = "••••";
/// A cell longer than this is hidden unread, so the checks below stay short.
const MAX_CHARS: usize = 256;
/// Digits, mask characters counted, from which a cell is hidden unless its format is allowed.
const DIGITS: usize = 7;
/// Characters that stand for a hidden digit.
const MASKS: &str = "*\u{2022}\u{25cf}#\u{d7}\u{25cb}Xx";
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

/// One cell as a sample, `None` when it is empty.
#[must_use]
pub fn sample_text(label: &str, target: Option<&str>, text: &str) -> Option<String> {
    let typed = text.trim();
    if typed.is_empty() {
        return None;
    }
    // A column mapped to nothing, or to another field, keeps the masking its header implies.
    let implied = employee_import_field_for_header(label).map(|field| field.target);
    let is = |field: &str| target == Some(field) || implied == Some(field);
    let lower = label.to_lowercase();
    let header_says = |words: &[String]| words.iter().any(|word| lower.contains(word.as_str()));
    if is("rrn") {
        return Some(mask::rrn());
    }
    if is("birth_date") || header_says(&HEADERS.sample_birth_fragments) {
        return Some(mask::birth().to_owned());
    }
    if is("phone")
        || is("worksite_address")
        || is_dropped_employee_import_header(label)
        || is_restricted_employee_import_header(label)
        || is_location_header(label)
        || header_says(&HEADERS.sample_hidden_fragments)
        || typed.chars().nth(MAX_CHARS).is_some()
    {
        return Some(HIDDEN.to_owned());
    }
    let folded: String = typed.nfkc().collect();
    let text = folded.trim();
    let digits = text
        .chars()
        .filter(|c| c.is_numeric() || MASKS.contains(*c))
        .count();
    let allowed = !text.contains('@')
        && (digits < DIGITS || dated(text) || grouped_amount(text) || own_format(target, text));
    Some(if allowed {
        match typed.char_indices().nth(SAMPLE_CHARS) {
            Some((at, _)) => format!("{}…", &typed[..at]),
            None => typed.to_owned(),
        }
    } else {
        HIDDEN.to_owned()
    })
}

/// Whole a date, a date with a time of day, or a range of two dates.
fn dated(text: &str) -> bool {
    if let Some(colon) = text.find(':') {
        // The time starts after the last space or `T` before its first colon.
        return text[..colon]
            .rfind([' ', 'T'])
            .is_some_and(|at| calendar_date(text[..at].trim()) && clock(text[at + 1..].trim()));
    }
    let dash = |c: char| matches!(c, '~' | '-' | '\u{2013}' | '\u{2014}');
    // Two dates hold five separators at most: more is no range, and the splits stay few.
    calendar_date(text)
        || (text.chars().filter(|c| dash(*c)).count() <= 5
            && text.char_indices().any(|(at, c)| {
                dash(c)
                    && calendar_date(text[..at].trim())
                    && calendar_date(text[at + c.len_utf8()..].trim())
            }))
}

/// Whole a calendar date as the import reads one, never an Excel day number.
fn calendar_date(text: &str) -> bool {
    let serial = text.len() != 8
        && text.matches('.').count() < 2
        && text.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    !serial && !text.contains(':') && parse_import_date(text).is_some()
}

/// A time of day: `9:30`, `09:30:00` or `09:30:00.000`, with an optional AM or PM.
fn clock(time: &str) -> bool {
    let upper = time.to_ascii_uppercase();
    let time = upper
        .strip_suffix("AM")
        .or_else(|| upper.strip_suffix("PM"))
        .unwrap_or(&upper)
        .trim_end();
    let (time, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let parts: Vec<&str> = time.split(':').collect();
    (2..=3).contains(&parts.len())
        && parts
            .iter()
            .enumerate()
            .all(|(at, part)| digits(part, if at == 0 { 1..=2 } else { 2..=2 }))
        && digits(fraction, 1..=9)
}

/// Whole a thousands-grouped amount: `3,500,000`, `-1,200.50`.
fn grouped_amount(text: &str) -> bool {
    let text = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    whole.contains(',')
        && digits(first, 1..=3)
        && !first.starts_with('0')
        && groups.all(|group| digits(group, 3..=3))
        && digits(fraction, 1..=9)
}

/// Whole its mapped target's own format: an employee number, a business registration number
/// written 3-2-5, or an organization unit or job code. An employee number of ten bare digits
/// cannot be told from a mobile number that lost its 0, and is shown.
fn own_format(target: Option<&str>, text: &str) -> bool {
    match target {
        Some("employee_number") => {
            code(text, 0..=4, 4..=10).is_some_and(|number| !number.starts_with('0'))
        }
        Some("company_brn") => {
            let parts: Vec<&str> = text.split('-').collect();
            parts.len() == 3
                && [3, 2, 5]
                    .iter()
                    .zip(&parts)
                    .all(|(count, part)| digits(part, *count..=*count))
        }
        Some("org_unit" | "job") => code(text, 1..=4, 1..=6).is_some(),
        _ => false,
    }
}

/// `text` whole as ASCII letters, an optional `-` or `_`, then digits, in the given counts:
/// its digits.
fn code(
    text: &str,
    letters: RangeInclusive<usize>,
    numbers: RangeInclusive<usize>,
) -> Option<&str> {
    let split = text
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let (head, rest) = text.split_at(split);
    let rest = rest.strip_prefix(['-', '_']).unwrap_or(rest);
    (letters.contains(&head.len()) && digits(rest, numbers)).then_some(rest)
}

/// `text` is ASCII digits only, as many as `count` allows.
fn digits(text: &str, count: RangeInclusive<usize>) -> bool {
    count.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
#[path = "samples_tests.rs"]
mod tests;
