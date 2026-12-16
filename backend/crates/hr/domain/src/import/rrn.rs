//! Resident registration number (RRN) value detection for import cells,
//! headers, file and sheet names (moved from `app/src/hr.rs`, R2-import).

use super::cells::half_width;
use super::rrn_value::Rrn;

/// Every spelling the vault accepts, plus embedded RRN shapes even when the
/// birth date is invalid. Used for cells, headers, names and stored text.
pub fn is_rrn_value(text: &str) -> bool {
    // Every spelling holds 11 digits at least (a 2000s number Excel stripped of its zeros); most
    // cells hold fewer, and every cell of a mapped column is read.
    if text
        .chars()
        .filter(|c| c.is_ascii_digit() || ('\u{ff10}'..='\u{ff19}').contains(c))
        .count()
        < 11
    {
        return false;
    }
    // Any run of non-alphanumerics reads as one dash, so a number typed with dots, slashes,
    // underscores or spaces is caught as the dashed one is; a list of separators is how one slips
    // through. The Hangul letter, long vowel mark and ideograph that look like a dash are named.
    let mut normalized = String::with_capacity(text.len());
    for c in half_width(text).chars() {
        if c.is_alphanumeric() && !matches!(c, '\u{3161}' | '\u{30fc}' | '\u{4e00}') {
            normalized.push(c);
        } else if !normalized.ends_with('-') {
            normalized.push('-');
        }
    }
    contains_rrn_shaped(&normalized) || Rrn::parse(text).is_ok() || Rrn::parse(&normalized).is_ok()
}

/// Thirteen digits, with optional spaces and a dash after the birth date,
/// not touching another digit. The gender digit is 1–8.
pub fn contains_rrn_shaped(text: &str) -> bool {
    let b = text.as_bytes();
    let digits = |from: usize, n: usize| {
        b.get(from..from + n)
            .is_some_and(|run| run.iter().all(u8::is_ascii_digit))
    };
    (0..b.len()).any(|start| {
        if (start > 0 && b[start - 1].is_ascii_digit()) || !digits(start, 6) {
            return false;
        }
        let mut i = start + 6;
        while b.get(i) == Some(&b' ') {
            i += 1;
        }
        if b.get(i) == Some(&b'-') {
            i += 1;
        }
        while b.get(i) == Some(&b' ') {
            i += 1;
        }
        matches!(b.get(i), Some(b'1'..=b'8'))
            && digits(i + 1, 6)
            && !b.get(i + 7).is_some_and(u8::is_ascii_digit)
    })
}
