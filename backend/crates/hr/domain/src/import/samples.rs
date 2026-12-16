// SPDX-License-Identifier: LicenseRef-Proprietary
//! A column's first values as the column editor shows them, in the preview
//! response only (never stored). A column's header is read once, as NFKC,
//! lowercase, without spaces or punctuation: a registration-number or birth-date
//! column shows its mask, and a column whose header is on the personal list is
//! hidden. Otherwise a cell is hidden when it is longer than [`MAX_CHARS`] before
//! trimming or holds an at sign; read in its NFKC form, one with fewer than
//! [`DIGITS`] digits (mask characters counted) is shown, free text under an
//! unrecognised header included; one with more is shown only when it is whole a
//! day on the calendar (`calendar_date`), that day and a time of day (`clock`), a
//! range of two days, a thousands-grouped amount of at most 12 digits (fraction
//! included) or its mapped target's own format. Shown text is as typed, cut short.

use std::ops::RangeInclusive;
use std::sync::LazyLock;

use unicode_normalization::UnicodeNormalization;

use super::cells::korean_ymd_checked;
use super::classification::{
    employee_import_field_for_header, is_dropped_employee_import_header, is_location_header,
    is_restricted_employee_import_header,
};
use super::pii::days_in_month;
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
    let mut headers: SampleHeaders = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .expect("embedded import header rules must hold the sample header words");
    for word in headers
        .sample_hidden_fragments
        .iter_mut()
        .chain(&mut headers.sample_birth_fragments)
    {
        *word = header_key(word);
    }
    headers
});

/// A header as the sample rules match it: NFKC (which also composes decomposed Hangul),
/// lowercase, without spaces or punctuation.
fn header_key(header: &str) -> String {
    header
        .nfkc()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// How a column's cells are shown, decided once from its header and mapped target.
#[derive(Clone, Copy, Debug)]
pub enum SampleColumn<'a> {
    Registration,
    Birth,
    Hidden,
    /// Each cell is read on its own; the mapped target's own format is shown.
    Open(Option<&'a str>),
}

impl<'a> SampleColumn<'a> {
    #[must_use]
    pub fn new(label: &str, target: Option<&'a str>) -> Self {
        let key = header_key(label);
        // A column mapped to nothing, or to another field, keeps the masking its header implies.
        let implied = employee_import_field_for_header(label)
            .or_else(|| employee_import_field_for_header(&key))
            .map(|field| field.target);
        let is = |field: &str| target == Some(field) || implied == Some(field);
        let says = |words: &[String]| words.iter().any(|word| key.contains(word.as_str()));
        let personal = |header: &str| {
            is_dropped_employee_import_header(header)
                || is_restricted_employee_import_header(header)
                || is_location_header(header)
        };
        if is("rrn") {
            Self::Registration
        } else if is("birth_date") || says(&HEADERS.sample_birth_fragments) {
            Self::Birth
        } else if is("phone")
            || is("worksite_address")
            || super::facts::STAGED_FACTS.iter().any(|field| is(field))
            || personal(label)
            || personal(&key)
            || says(&HEADERS.sample_hidden_fragments)
        {
            Self::Hidden
        } else {
            Self::Open(target)
        }
    }

    /// One cell as a sample, `None` when it is empty.
    #[must_use]
    pub fn sample(self, text: &str) -> Option<String> {
        let typed = text.trim();
        if typed.is_empty() {
            return None;
        }
        let target = match self {
            Self::Registration => return Some(mask::rrn()),
            Self::Birth => return Some(mask::birth().to_owned()),
            Self::Hidden => return Some(HIDDEN.to_owned()),
            Self::Open(target) => target,
        };
        if text.chars().nth(MAX_CHARS).is_some() {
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
}

/// One cell as a sample, its column read from `label` and `target`; `None` when it is empty.
#[must_use]
pub fn sample_text(label: &str, target: Option<&str>, text: &str) -> Option<String> {
    SampleColumn::new(label, target).sample(text)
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

/// Whole a day on the calendar from 1900: `YYYYMMDD`; `YYYY-M-D`, `YYYY.M.D` or `YYYY/M/D` with
/// one separator throughout and a month and day of one or two digits; the spaced `YYYY. M. D.`
/// with its last dot optional; or the year, month and day each followed by its Korean marker.
fn calendar_date(text: &str) -> bool {
    if let Ok(Some(dotted)) = korean_ymd_checked(text) {
        return in_parts(&dotted, ".");
    }
    if text.contains(". ") {
        return in_parts(text.strip_suffix('.').unwrap_or(text), ". ");
    }
    let b = text.as_bytes();
    (b.len() == 8 && day(&b[..4], &b[4..6], &b[6..]))
        || ["-", ".", "/"].iter().any(|sep| in_parts(text, sep))
}

/// A four-digit year, a month and a day of one or two digits, split by `sep`: a day on the calendar.
fn in_parts(text: &str, sep: &str) -> bool {
    let parts: Vec<&[u8]> = text.split(sep).map(str::as_bytes).collect();
    matches!(parts.as_slice(), [y, m, d] if y.len() == 4
        && (1..=2).contains(&m.len())
        && (1..=2).contains(&d.len())
        && day(y, m, d))
}

/// ASCII digits naming a day on the calendar from 1900.
fn day(year: &[u8], month: &[u8], day: &[u8]) -> bool {
    let (Some(year), Some(month), Some(day)) = (number(year), number(month), number(day)) else {
        return false;
    };
    year >= 1900 && (1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day)
}

/// Whole a time of the day: `H:MM` or `HH:MM`, optional `:SS` and then a fraction of up to three
/// digits, and an optional `AM` or `PM` after an hour from 1 to 12.
fn clock(time: &str) -> bool {
    let upper = time.to_ascii_uppercase();
    let (time, hours) = match upper
        .strip_suffix("AM")
        .or_else(|| upper.strip_suffix("PM"))
    {
        Some(time) => (time.trim_end(), 1..=12),
        None => (upper.as_str(), 0..=23),
    };
    let (time, fraction) = time
        .split_once('.')
        .map_or((time, None), |(t, f)| (t, Some(f)));
    let parts: Vec<&[u8]> = time.as_bytes().split(|b| *b == b':').collect();
    let within = |part: &[u8], count: RangeInclusive<usize>, values: RangeInclusive<u32>| {
        count.contains(&part.len()) && number(part).is_some_and(|n| values.contains(&n))
    };
    match parts.as_slice() {
        [h, m] => fraction.is_none() && within(h, 1..=2, hours) && within(m, 2..=2, 0..=59),
        [h, m, s] => {
            within(h, 1..=2, hours)
                && within(m, 2..=2, 0..=59)
                && within(s, 2..=2, 0..=59)
                && fraction.is_none_or(|f| digits(f, 1..=3))
        }
        _ => false,
    }
}

/// ASCII digits only, as a number.
fn number(digits: &[u8]) -> Option<u32> {
    digits.iter().try_fold(0_u32, |n, b| {
        b.is_ascii_digit().then(|| n * 10 + u32::from(b - b'0'))
    })
}

/// Whole a thousands-grouped amount: `3,500,000`, `-1,200.50`.
fn grouped_amount(text: &str) -> bool {
    let text = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    // Thirteen digits and more, fraction counted, could be a registration number.
    whole.contains(',')
        && text.bytes().filter(u8::is_ascii_digit).count() <= 12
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

#[cfg(test)]
#[path = "samples_header_tests.rs"]
mod header_tests;

#[cfg(test)]
#[path = "samples_date_tests.rs"]
mod date_tests;
