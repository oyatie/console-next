// SPDX-License-Identifier: LicenseRef-Proprietary
//! Preflight XML screening for OOXML workbook relationships, workbook metadata,
//! and worksheet `<dimension>` declarations before calamine reads a sheet.

use std::collections::HashMap;

use super::codes;

const MAX_ROWS: u32 = 1_048_576;
const MAX_COLUMNS: u32 = 16_384;

fn coordinate(value: &[u8]) -> Option<(u32, u32)> {
    let split = value.iter().position(u8::is_ascii_digit)?;
    let (letters, digits) = value.split_at(split);
    if letters.is_empty() || digits.is_empty() {
        return None;
    }
    let column = letters.iter().try_fold(0u32, |n, byte| {
        byte.is_ascii_alphabetic().then_some(())?;
        n.checked_mul(26)?
            .checked_add(u32::from(byte.to_ascii_uppercase() - b'A') + 1)
    })?;
    let row = digits.iter().try_fold(0u32, |n, byte| {
        byte.is_ascii_digit().then_some(())?;
        n.checked_mul(10)?.checked_add(u32::from(byte - b'0'))
    })?;
    (row > 0 && row <= MAX_ROWS && column <= MAX_COLUMNS).then_some((row, column))
}

fn valid_dimension(value: &[u8]) -> bool {
    let mut parts = value.split(|byte| *byte == b':');
    let Some(start) = parts.next().and_then(coordinate) else {
        return false;
    };
    match parts.next() {
        None => true,
        Some(end) => {
            parts.next().is_none()
                && coordinate(end).is_some_and(|end| end.0 >= start.0 && end.1 >= start.1)
        }
    }
}

pub(super) fn attributes(mut attributes: &[u8]) -> Option<HashMap<&[u8], &[u8]>> {
    let mut values = HashMap::new();
    loop {
        attributes = attributes.trim_ascii_start();
        if attributes.is_empty() || attributes == b"/" {
            return Some(values);
        }
        let end = attributes
            .iter()
            .position(|b| b.is_ascii_whitespace() || *b == b'=')?;
        let name = &attributes[..end];
        attributes = attributes[end..]
            .trim_ascii_start()
            .strip_prefix(b"=")?
            .trim_ascii_start();
        let (&quote, rest) = attributes.split_first()?;
        if !matches!(quote, b'\'' | b'"') {
            return None;
        }
        let end = rest.iter().position(|b| *b == quote)?;
        if values.insert(name, &rest[..end]).is_some() {
            return None;
        }
        attributes = &rest[end + 1..];
    }
}

#[cfg(test)]
std::thread_local! {
    pub(super) static CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Inspect worksheet markup prior to `<sheetData>`, rejecting DTDs, non-UTF-8
/// encodings, NUL bytes, and malformed or reversed `<dimension>` references.
///
/// # Errors
/// Returns [`codes::CORRUPT`] for invalid UTF-8, NUL bytes, `<!DOCTYPE>`,
/// non-UTF-8 XML declarations, or invalid `<dimension ref="...">` tokens.
#[cfg(test)]
pub(super) fn check(xml: &[u8]) -> Result<(), &'static str> {
    check_hidden_columns(xml).map(|_| ())
}

/// [`check`], and the 0-based columns the sheet's `<cols>` hides (sorted). A
/// `<col>` whose range is not a column range hides nothing: it is a display
/// hint, never a reason to refuse the file.
///
/// # Errors
/// As [`check`].
pub(super) fn check_hidden_columns(xml: &[u8]) -> Result<Vec<u32>, &'static str> {
    #[cfg(test)]
    CHECKS.update(|count| count + 1);
    // Ranges, merged once at the end: a column is never added once per `<col>` that covers it.
    let mut ranges = Vec::new();
    let mut cols = 0_u32;
    tags(xml, |name, attrs| {
        if name == b"sheetData" {
            return Ok(false);
        }
        if name == b"dimension"
            && !attributes(attrs)
                .and_then(|values| values.get(b"ref".as_slice()).copied())
                .is_some_and(valid_dimension)
        {
            return Err(codes::CORRUPT);
        }
        if name == b"col" {
            // A sheet has no more distinct column ranges than columns.
            cols += 1;
            if cols > MAX_COLUMNS {
                return Err(codes::GRID_TOO_LARGE);
            }
        }
        if name == b"col"
            && let Some(values) = attributes(attrs)
            && values
                .get(b"hidden".as_slice())
                .is_some_and(|v| matches!(*v, b"1" | b"true"))
        {
            let number = |key: &[u8]| {
                values
                    .get(key)
                    .and_then(|v| std::str::from_utf8(v).ok()?.parse::<u32>().ok())
            };
            if let (Some(min), Some(max)) = (number(b"min"), number(b"max"))
                && (1..=MAX_COLUMNS).contains(&min)
                && max >= min
            {
                ranges.push((min - 1, max.min(MAX_COLUMNS)));
            }
        }
        Ok(true)
    })?;
    ranges.sort_unstable();
    let (mut hidden, mut next) = (Vec::new(), 0);
    for (start, end) in ranges {
        hidden.extend(start.max(next)..end);
        next = next.max(end);
    }
    Ok(hidden)
}

pub(super) fn tags(
    mut xml: &[u8],
    mut visit: impl FnMut(&[u8], &[u8]) -> Result<bool, &'static str>,
) -> Result<(), &'static str> {
    if std::str::from_utf8(xml).is_err() || xml.contains(&0) {
        return Err(codes::CORRUPT);
    }
    let mut visiting = true;
    while let Some(start) = xml.iter().position(|b| *b == b'<') {
        xml = &xml[start + 1..];
        let terminator = if xml.starts_with(b"!--") {
            Some(b"-->".as_slice())
        } else if xml.starts_with(b"![CDATA[") {
            Some(b"]]>".as_slice())
        } else if xml.starts_with(b"?") {
            Some(b"?>".as_slice())
        } else {
            None
        };
        if let Some(end) = terminator {
            let open = match end {
                b"-->" => 3,
                b"]]>" => 8,
                _ => 1,
            };
            let Some(at) = xml[open..].windows(end.len()).position(|w| w == end) else {
                return Ok(());
            };
            if end == b"?>"
                && xml.starts_with(b"?xml")
                && xml.get(4).is_some_and(u8::is_ascii_whitespace)
            {
                let values = attributes(&xml[4..open + at]).ok_or(codes::CORRUPT)?;
                if values.get(b"encoding".as_slice()).is_some_and(|encoding| {
                    !encoding.eq_ignore_ascii_case(b"utf-8")
                        && !encoding.eq_ignore_ascii_case(b"utf8")
                }) {
                    return Err(codes::CORRUPT);
                }
            }
            xml = &xml[open + at + end.len()..];
            continue;
        }
        if xml
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"!DOCTYPE"))
        {
            return Err(codes::CORRUPT);
        }
        let mut quote = None;
        let Some(end) = xml.iter().position(|b| match (quote, *b) {
            (Some(q), b) if q == b => {
                quote = None;
                false
            }
            (None, b'\'' | b'"') => {
                quote = Some(*b);
                false
            }
            (None, b'>') => true,
            _ => false,
        }) else {
            return Ok(());
        };
        let tag = &xml[..end];
        if tag.starts_with(b"/") {
            xml = &xml[end + 1..];
            continue;
        }
        let tag = tag.strip_suffix(b"/").unwrap_or(tag);
        let name_end = tag
            .iter()
            .position(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
            .unwrap_or(tag.len());
        let name = tag[..name_end]
            .splitn(2, |b| *b == b':')
            .last()
            .unwrap_or_default();
        if visiting {
            visiting = visit(name, &tag[name_end..])?;
        }
        xml = &xml[end + 1..];
    }
    Ok(())
}
