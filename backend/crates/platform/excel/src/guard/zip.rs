// SPDX-License-Identifier: LicenseRef-Proprietary
//! ZIP container preflight for uploaded `.xlsx` workbooks.
//!
//! Strictly validates EOCD and Central Directory boundaries, rejects ZIP64,
//! multi-disk archives, encryption, and unsupported compression methods, counts
//! real inflated output with constant memory, confirms the opened `ZipArchive`
//! exposes the exact same entry names and sizes, and screens XML `<dimension>`
//! headers before parsing worksheets.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Cursor;

use calamine::{Xlsx, XlsxError};

use super::inflate::{InflateError, inflated_bytes, inflated_len};
use super::{WorkbookCaps, codes};

const EOCD_SIG: u32 = 0x0605_4b50;
const CDH_SIG: u32 = 0x0201_4b50;
const LFH_SIG: u32 = 0x0403_4b50;
/// Compression ratio checks apply only to entries expanding past 1 MiB.
const RATIO_FLOOR_BYTES: u64 = 1 << 20;

/// Verified container statistics from a passing ZIP preflight scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZipStats {
    pub entries: usize,
    pub expanded_bytes: u64,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn eocd(bytes: &[u8]) -> Option<usize> {
    let floor = bytes.len().saturating_sub(22 + usize::from(u16::MAX));
    (floor..=bytes.len().checked_sub(22)?)
        .rev()
        .find(|&at| u32_at(bytes, at) == Some(EOCD_SIG))
}

struct Entry<'a> {
    name: &'a [u8],
    method: u16,
    flags: u16,
    compressed: u64,
    declared: u64,
    local: usize,
}

fn entries<'a>(bytes: &'a [u8], caps: &WorkbookCaps) -> Result<Vec<Entry<'a>>, &'static str> {
    let end = eocd(bytes).ok_or(codes::CORRUPT)?;
    let disk_num = u16_at(bytes, end + 4).ok_or(codes::CORRUPT)?;
    let cd_start_disk = u16_at(bytes, end + 6).ok_or(codes::CORRUPT)?;
    let entries_on_disk = u16_at(bytes, end + 8).ok_or(codes::CORRUPT)?;
    let total = u16_at(bytes, end + 10).ok_or(codes::CORRUPT)?;
    let cd_size = u32_at(bytes, end + 12).ok_or(codes::CORRUPT)?;
    let cd_offset = u32_at(bytes, end + 16).ok_or(codes::CORRUPT)?;
    let comment_len = usize::from(u16_at(bytes, end + 20).ok_or(codes::CORRUPT)?);
    if [disk_num, cd_start_disk, entries_on_disk, total].contains(&u16::MAX)
        || [cd_size, cd_offset].contains(&u32::MAX)
    {
        return Err(codes::EXPANDS_TOO_FAR);
    }
    if disk_num != 0 || cd_start_disk != 0 || entries_on_disk != total {
        return Err(codes::CORRUPT);
    }
    let eof = end
        .checked_add(22)
        .and_then(|n| n.checked_add(comment_len))
        .ok_or(codes::CORRUPT)?;
    if eof != bytes.len() {
        return Err(codes::CORRUPT);
    }
    let mut at = cd_offset as usize;
    let cd_end = at.checked_add(cd_size as usize).ok_or(codes::CORRUPT)?;
    if cd_end != end {
        return Err(codes::CORRUPT);
    }
    if usize::from(total) > caps.max_entries {
        return Err(codes::TOO_MANY_ENTRIES);
    }
    let mut out = Vec::with_capacity(usize::from(total));
    for _ in 0..total {
        if at >= end || u32_at(bytes, at) != Some(CDH_SIG) {
            return Err(codes::CORRUPT);
        }
        let field = |off: usize| u16_at(bytes, at + off).ok_or(codes::CORRUPT);
        let word = |off: usize| u32_at(bytes, at + off).ok_or(codes::CORRUPT);
        let (compressed, declared, local) = (word(20)?, word(24)?, word(42)?);
        if [compressed, declared, local].contains(&u32::MAX) {
            return Err(codes::EXPANDS_TOO_FAR);
        }
        let name_len = usize::from(field(28)?);
        let name_end = at
            .checked_add(46)
            .and_then(|n| n.checked_add(name_len))
            .ok_or(codes::CORRUPT)?;
        if name_end > end {
            return Err(codes::CORRUPT);
        }
        out.push(Entry {
            name: bytes.get(at + 46..name_end).ok_or(codes::CORRUPT)?,
            flags: field(8)?,
            method: field(10)?,
            compressed: u64::from(compressed),
            declared: u64::from(declared),
            local: local as usize,
        });
        let extra_len = usize::from(field(30)?);
        let comment_len = usize::from(field(32)?);
        at = name_end
            .checked_add(extra_len)
            .and_then(|n| n.checked_add(comment_len))
            .ok_or(codes::CORRUPT)?;
        if at > end {
            return Err(codes::CORRUPT);
        }
    }
    if at != end {
        return Err(codes::CORRUPT);
    }
    Ok(out)
}

fn data<'a>(bytes: &'a [u8], entry: &Entry<'_>) -> Result<&'a [u8], &'static str> {
    let at = entry.local;
    if u32_at(bytes, at) != Some(LFH_SIG) {
        return Err(codes::CORRUPT);
    }
    let name = usize::from(u16_at(bytes, at + 26).ok_or(codes::CORRUPT)?);
    let extra = usize::from(u16_at(bytes, at + 28).ok_or(codes::CORRUPT)?);
    let start = at
        .checked_add(30)
        .and_then(|n| n.checked_add(name))
        .and_then(|n| n.checked_add(extra))
        .ok_or(codes::CORRUPT)?;
    let len = usize::try_from(entry.compressed).map_err(|_| codes::CORRUPT)?;
    let end = start.checked_add(len).ok_or(codes::CORRUPT)?;
    bytes.get(start..end).ok_or(codes::CORRUPT)
}

fn scan_entries(
    bytes: &[u8],
    list: &[Entry<'_>],
    caps: &WorkbookCaps,
) -> Result<ZipStats, &'static str> {
    let mut stats = ZipStats {
        entries: list.len(),
        expanded_bytes: 0,
    };
    for entry in list {
        if entry.flags & 1 != 0 {
            return Err(codes::CORRUPT);
        }
        let budget = caps.max_expanded_bytes.saturating_sub(stats.expanded_bytes);
        let raw = data(bytes, entry)?;
        let size = match entry.method {
            0 => entry.compressed,
            8 => inflated_len(raw, budget).map_err(|error| match error {
                InflateError::Limit => codes::EXPANDS_TOO_FAR,
                InflateError::Invalid => codes::CORRUPT,
            })?,
            _ => return Err(codes::CORRUPT),
        };
        if size != entry.declared {
            return Err(codes::CORRUPT);
        }
        if size > budget {
            return Err(codes::EXPANDS_TOO_FAR);
        }
        if size > RATIO_FLOOR_BYTES && size / entry.compressed.max(1) > caps.max_ratio {
            return Err(codes::COMPRESSION_RATIO);
        }
        stats.expanded_bytes += size;
    }
    Ok(stats)
}

/// Compare the guarded central-directory manifest against the `(raw_name, size)`
/// list opened by `ZipArchive`.
///
/// # Errors
/// Returns [`codes::CORRUPT`] if entry count, entry names, or uncompressed sizes differ.
pub fn verify_archive_manifest(
    guarded: &[(&[u8], u64)],
    opened: &[(Vec<u8>, u64)],
) -> Result<(), &'static str> {
    if guarded.len() != opened.len() {
        return Err(codes::CORRUPT);
    }
    for ((exp_name, exp_size), (act_name, act_size)) in guarded.iter().zip(opened.iter()) {
        if *exp_name != act_name.as_slice() || exp_size != act_size {
            return Err(codes::CORRUPT);
        }
    }
    Ok(())
}

/// Walk every ZIP entry and count its real inflated size under `caps`.
///
/// # Errors
/// Returns a refusal code from [`codes`] on entry-count, expanded-size,
/// compression-ratio, encryption, ZIP64, or corruption violations.
pub fn scan_zip(bytes: &[u8], caps: &WorkbookCaps) -> Result<ZipStats, &'static str> {
    let list = entries(bytes, caps)?;
    scan_entries(bytes, &list, caps)
}

/// What the preflight read: the container, its entries, and each `<sheet>`'s
/// hidden columns in workbook order.
type Screened<'a> = (ZipStats, Vec<Entry<'a>>, Vec<Vec<u32>>);

fn check_dimensions_with_entries<'a>(
    bytes: &'a [u8],
    caps: &WorkbookCaps,
) -> Result<Screened<'a>, &'static str> {
    let list = entries(bytes, caps)?;
    let stats = scan_entries(bytes, &list, caps)?;
    let expected: Vec<(&[u8], u64)> = list.iter().map(|e| (e.name, e.declared)).collect();
    let opened = Xlsx::zip_archive_manifest(Cursor::new(bytes)).map_err(|_| codes::CORRUPT)?;
    verify_archive_manifest(&expected, &opened)?;

    let parts: HashMap<_, _> = list
        .iter()
        .map(|entry| {
            let name: Vec<_> = entry
                .name
                .iter()
                .map(|b| {
                    if *b == b'\\' {
                        b'/'
                    } else {
                        b.to_ascii_lowercase()
                    }
                })
                .collect();
            (name, entry)
        })
        .collect();
    let part = |name: &str| -> Result<Cow<'_, [u8]>, &'static str> {
        let entry = parts
            .get(&name.as_bytes().to_ascii_lowercase())
            .ok_or(codes::CORRUPT)?;
        let raw = data(bytes, entry)?;
        if entry.method == 8 {
            inflated_bytes(raw, entry.declared)
                .map(Cow::Owned)
                .map_err(|_| codes::CORRUPT)
        } else {
            Ok(Cow::Borrowed(raw))
        }
    };
    let mut relationships = HashMap::new();
    super::dimension::tags(&part("xl/_rels/workbook.xml.rels")?, |name, attrs| {
        if name == b"Relationship" {
            let values = super::dimension::attributes(attrs).ok_or(codes::CORRUPT)?;
            if let (Some(id), Some(target)) = (
                values.get(b"Id".as_slice()).copied(),
                values.get(b"Target".as_slice()).copied(),
            ) {
                let target = std::str::from_utf8(target).map_err(|_| codes::CORRUPT)?;
                let path = if let Some(rest) = target.strip_prefix("/xl/") {
                    format!("xl/{rest}")
                } else if target.starts_with("xl/") {
                    target.to_owned()
                } else {
                    format!("xl/{target}")
                };
                if relationships.insert(id.to_vec(), path).is_some() {
                    return Err(codes::CORRUPT);
                }
            }
        }
        Ok(true)
    })?;
    let mut screened = HashMap::<String, Vec<u32>>::new();
    let mut hidden = Vec::new();
    super::dimension::tags(&part("xl/workbook.xml")?, |name, attrs| {
        if name == b"sheet" {
            // One list per sheet so far: this sheet would be the next.
            if hidden.len() >= caps.max_entries {
                return Err(codes::TOO_MANY_ENTRIES);
            }
            let mut columns = Vec::new();
            for (key, id) in super::dimension::attributes(attrs).ok_or(codes::CORRUPT)? {
                if key.splitn(2, |b| *b == b':').last() == Some(b"id".as_slice()) {
                    let path = relationships.get(id).ok_or(codes::CORRUPT)?;
                    let key = path.to_ascii_lowercase();
                    if !screened.contains_key(&key) {
                        let found = super::dimension::check_hidden_columns(&part(path)?)?;
                        screened.insert(key.clone(), found);
                    }
                    columns.clone_from(&screened[&key]);
                }
            }
            hidden.push(columns);
        }
        Ok(true)
    })?;
    Ok((stats, list, hidden))
}

/// Run [`scan_zip`], verify `ZipArchive` entry parity, and preflight XML
/// relationships, workbook metadata, and worksheet `<dimension>` tags.
///
/// # Errors
/// Returns a refusal code from [`codes`] on ZIP container, archive mismatch, or XML failure.
pub fn check_dimensions(bytes: &[u8], caps: &WorkbookCaps) -> Result<ZipStats, &'static str> {
    check_dimensions_with_entries(bytes, caps).map(|(stats, _, _)| stats)
}

/// [`check_dimensions`], answering each sheet's hidden columns (0-based,
/// sorted): one list per `<sheet>` of the workbook, in the order calamine
/// lists the sheets.
///
/// # Errors
/// As [`check_dimensions`].
pub fn check_dimensions_hidden_columns(
    bytes: &[u8],
    caps: &WorkbookCaps,
) -> Result<Vec<Vec<u32>>, &'static str> {
    check_dimensions_with_entries(bytes, caps).map(|(_, _, hidden)| hidden)
}

/// Open `calamine::Xlsx` while confirming the opened `ZipArchive` exposes the
/// exact guarded central-directory entry names and sizes before XML parts are read.
///
/// # Errors
/// Returns an [`XlsxError`] when `ZipArchive` opening, header consistency,
/// manifest parity, or workbook XML loading fails.
pub fn open_xlsx_checked<'a>(
    bytes: &'a [u8],
    caps: &WorkbookCaps,
) -> Result<Xlsx<Cursor<&'a [u8]>>, XlsxError> {
    let list = entries(bytes, caps)
        .map_err(|_| XlsxError::Unexpected("zip central directory preflight failed"))?;
    let expected: Vec<(&[u8], u64)> = list.iter().map(|e| (e.name, e.declared)).collect();
    Xlsx::open_with_zip_check(Cursor::new(bytes), |opened| {
        verify_archive_manifest(&expected, opened)
            .map_err(|_| XlsxError::Unexpected("zip archive manifest mismatch"))
    })
}

/// Run full ZIP and XML preflight, then open `calamine::Xlsx` while confirming
/// the opened `ZipArchive` exposes the exact guarded entry names and sizes
/// before XML parts are read.
///
/// # Errors
/// Returns a refusal code from [`codes`] on preflight, archive mismatch, or open failure.
pub fn open_xlsx_guarded<'a>(
    bytes: &'a [u8],
    caps: &WorkbookCaps,
) -> Result<Xlsx<Cursor<&'a [u8]>>, &'static str> {
    let (_, list, _) = check_dimensions_with_entries(bytes, caps)?;
    let expected: Vec<(&[u8], u64)> = list.iter().map(|e| (e.name, e.declared)).collect();
    Xlsx::open_with_zip_check(Cursor::new(bytes), |opened| {
        verify_archive_manifest(&expected, opened)
            .map_err(|_| XlsxError::Unexpected("zip archive manifest mismatch"))
    })
    .map_err(|_| codes::CORRUPT)
}

#[cfg(test)]
#[path = "zip_tests.rs"]
mod zip_tests;
