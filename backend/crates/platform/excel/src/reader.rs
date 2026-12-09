// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bounded streaming XLSX reader built on `calamine::Xlsx::worksheet_cells_reader`
//! and stdlib-only ZIP/XML preflight guards. Never allocates dense worksheet grids.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Cursor;

use calamine::{DataRef, ExcelDateTime, Reader, Xlsx};

pub use crate::guard::WorkbookCaps;
use crate::guard::{CellBudget, check_workbook_signature, codes, zip};

/// One non-empty physical row from a worksheet, preserving its 1-based Excel row index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkbookRow {
    pub row_number: usize,
    pub cells: Vec<String>,
}

/// Typed refusal returned by [`read_first_sheet_bounded`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkbookReadError {
    pub code: &'static str,
    pub message: String,
}

impl WorkbookReadError {
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.code
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for WorkbookReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for WorkbookReadError {}

fn format_excel_datetime(dt: &ExcelDateTime) -> Option<String> {
    let val = dt.as_f64();
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    let (year, month, day, hour, min, sec, milli) = dt.to_ymd_hms_milli();
    if val < 1.0 {
        return Some(format!("{hour:02}:{min:02}:{sec:02}"));
    }
    if hour == 0 && min == 0 && sec == 0 && milli == 0 {
        Some(format!("{year:04}-{month:02}-{day:02}"))
    } else {
        Some(format!(
            "{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}"
        ))
    }
}

fn format_cell(value: &DataRef<'_>) -> Option<String> {
    let non_blank = |s: &str| (!s.trim().is_empty()).then(|| s.to_owned());
    match value {
        DataRef::Empty => None,
        DataRef::Int(v) => Some(v.to_string()),
        DataRef::Float(v) => v.is_finite().then(|| v.to_string()),
        DataRef::Bool(v) => Some(if *v { "TRUE" } else { "FALSE" }.to_owned()),
        DataRef::String(s) => non_blank(s),
        DataRef::SharedString(s) => non_blank(s),
        DataRef::DateTime(dt) => format_excel_datetime(dt),
        DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => non_blank(s),
        DataRef::Error(e) => Some(e.to_string()),
    }
}

fn message_for_code(code: &'static str) -> &'static str {
    match code {
        codes::FILE_TOO_LARGE => "uploaded workbook exceeds maximum file size",
        codes::PROTECTED => "workbook is password- or DRM-protected",
        codes::NOT_XLSX => "uploaded file is not an XLSX workbook",
        codes::TOO_MANY_ENTRIES => "workbook contains more entries than allowed",
        codes::EXPANDS_TOO_FAR => "workbook expands beyond maximum allowed uncompressed size",
        codes::COMPRESSION_RATIO => "workbook exceeds maximum allowed compression ratio",
        codes::GRID_TOO_LARGE => "worksheet dimensions exceed maximum allowed grid size",
        codes::TOO_MANY_CELLS => "worksheet contains more populated cells than allowed",
        _ => "workbook structure is corrupt or unreadable",
    }
}

fn err_from_code(code: &'static str) -> WorkbookReadError {
    WorkbookReadError::new(code, message_for_code(code))
}

/// Stream the first worksheet of an untrusted `.xlsx` byte slice under strict
/// ZIP, XML, grid-extent, and populated-cell budgets.
///
/// # Errors
/// Returns a [`WorkbookReadError`] carrying a stable refusal code when the
/// workbook is oversized, encrypted/DRM-wrapped, a ZIP/ratio/grid bomb,
/// corrupt, or has no worksheets.
pub fn read_first_sheet_bounded(
    bytes: &[u8],
    caps: WorkbookCaps,
) -> Result<Vec<WorkbookRow>, WorkbookReadError> {
    if bytes.len() > caps.max_upload_bytes {
        return Err(err_from_code(codes::FILE_TOO_LARGE));
    }
    check_workbook_signature(bytes).map_err(err_from_code)?;
    zip::check_dimensions(bytes, &caps).map_err(err_from_code)?;

    let mut book = Xlsx::new(Cursor::new(bytes)).map_err(|_| err_from_code(codes::CORRUPT))?;
    let first_sheet = book
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| WorkbookReadError::new(codes::CORRUPT, "workbook has no worksheet"))?;

    let mut reader = book
        .worksheet_cells_reader(&first_sheet)
        .map_err(|_| err_from_code(codes::CORRUPT))?;
    let mut budget = CellBudget::new(caps);
    let dims = reader.dimensions();
    let declared_rows = u64::from(dims.end.0.saturating_sub(dims.start.0)) + 1;
    let declared_cols = u64::from(dims.end.1.saturating_sub(dims.start.1)) + 1;
    budget
        .check_box(declared_rows, declared_cols)
        .map_err(err_from_code)?;
    budget
        .check_box(u64::from(dims.end.0) + 1, u64::from(dims.end.1) + 1)
        .map_err(err_from_code)?;

    let mut rows_map: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut max_row = 0u32;
    let mut max_col = 0u32;
    while let Some(cell) = reader
        .next_cell()
        .map_err(|_| err_from_code(codes::CORRUPT))?
    {
        let Some(text) = format_cell(cell.get_value()) else {
            continue;
        };
        let (row, col) = cell.get_position();
        budget.count().map_err(err_from_code)?;
        max_row = max_row.max(row);
        max_col = max_col.max(col);
        budget
            .check_box(u64::from(max_row) + 1, u64::from(max_col) + 1)
            .map_err(err_from_code)?;
        let col_idx = usize::try_from(col).map_err(|_| err_from_code(codes::GRID_TOO_LARGE))?;
        if !rows_map.contains_key(&row) && rows_map.len() >= caps.max_rows {
            return Err(err_from_code(codes::GRID_TOO_LARGE));
        }
        let row_cells = rows_map.entry(row).or_default();
        if row_cells.len() <= col_idx {
            row_cells.resize(col_idx + 1, String::new());
        }
        row_cells[col_idx] = text;
    }

    let mut out = Vec::with_capacity(rows_map.len());
    for (row, cells) in rows_map {
        let row_number = usize::try_from(row)
            .ok()
            .and_then(|r| r.checked_add(1))
            .ok_or_else(|| err_from_code(codes::GRID_TOO_LARGE))?;
        out.push(WorkbookRow { row_number, cells });
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn test_caps() -> WorkbookCaps {
        WorkbookCaps {
            max_upload_bytes: 8 * 1024 * 1024,
            max_entries: 128,
            max_expanded_bytes: 32 * 1024 * 1024,
            max_ratio: 100,
            max_rows: 10_001,
            max_cols: 64,
            max_grid_cells: 640_064,
            max_cells: 200_000,
        }
    }

    fn build_zip(entries: &[(&str, u16, &[u8], u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for &(name, method, data, uncompressed_len) in entries {
            let offset = u32::try_from(out.len()).unwrap();
            let comp_len = u32::try_from(data.len()).unwrap();
            let name_bytes = name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).unwrap();
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&uncompressed_len.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&comp_len.to_le_bytes());
            central.extend_from_slice(&uncompressed_len.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = u32::try_from(out.len()).unwrap();
        let cd_size = u32::try_from(central.len()).unwrap();
        let count = u16::try_from(entries.len()).unwrap();
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn deflate_zeros(repeat_258_count: usize) -> (Vec<u8>, u32) {
        let mut bytes = Vec::new();
        let mut bit_buf = 0u64;
        let mut bit_count = 0u32;
        let mut push_lsb = |val: u32, n: u32| {
            bit_buf |= u64::from(val) << bit_count;
            bit_count += n;
            while bit_count >= 8 {
                bytes.push((bit_buf & 0xff) as u8);
                bit_buf >>= 8;
                bit_count -= 8;
            }
        };
        push_lsb(1, 1); // BFINAL = 1
        push_lsb(1, 2); // BTYPE = 01 (fixed Huffman)
        let mut push_huff = |code: u32, n: u32| {
            for shift in (0..n).rev() {
                push_lsb((code >> shift) & 1, 1);
            }
        };
        push_huff(0b0011_0000, 8); // literal 0x00
        for _ in 0..repeat_258_count {
            push_huff(0b1100_0101, 8); // sym 285 -> len 258
            push_huff(0b00000, 5); // dist 0 -> distance 1
        }
        push_huff(0b000_0000, 7); // sym 256 -> end of block
        if bit_count > 0 {
            bytes.push((bit_buf & 0xff) as u8);
        }
        let total = 1u32 + u32::try_from(repeat_258_count).unwrap() * 258;
        (bytes, total)
    }

    fn minimal_xlsx(sheet_xml: &[u8]) -> Vec<u8> {
        let workbook = br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
        let rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;
        let content_types = br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#;
        build_zip(&[
            (
                "[Content_Types].xml",
                0,
                content_types,
                u32::try_from(content_types.len()).unwrap(),
            ),
            (
                "xl/workbook.xml",
                0,
                workbook,
                u32::try_from(workbook.len()).unwrap(),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                0,
                rels,
                u32::try_from(rels.len()).unwrap(),
            ),
            (
                "xl/worksheets/sheet1.xml",
                0,
                sheet_xml,
                u32::try_from(sheet_xml.len()).unwrap(),
            ),
        ])
    }

    #[test]
    fn rejects_sparse_xfd1048576_oom_bomb_before_allocation() {
        let declared_bomb = br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <dimension ref="A1:XFD1048576"/>
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>ok</t></is></c></row>
    <row r="1048576"><c r="XFD1048576" t="inlineStr"><is><t>boom</t></is></c></row>
  </sheetData>
</worksheet>"#;
        let err = read_first_sheet_bounded(&minimal_xlsx(declared_bomb), test_caps()).unwrap_err();
        assert_eq!(err.code(), codes::GRID_TOO_LARGE);

        let undeclared_bomb = br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1048576"><c r="XFD1048576" t="inlineStr"><is><t>boom</t></is></c></row>
  </sheetData>
</worksheet>"#;
        let err =
            read_first_sheet_bounded(&minimal_xlsx(undeclared_bomb), test_caps()).unwrap_err();
        assert_eq!(err.code(), codes::GRID_TOO_LARGE);
    }

    #[test]
    fn rejects_deflate_zip_bomb_by_expanded_bytes_and_compression_ratio() {
        let (compressed, expanded) = deflate_zeros(8_200);
        assert!(expanded > 2 * 1024 * 1024);
        assert!(u64::from(expanded) / (compressed.len() as u64) > 100);
        let zip_bytes = build_zip(&[("payload.xml", 8, &compressed, expanded)]);

        let mut expand_caps = test_caps();
        expand_caps.max_expanded_bytes = 1024 * 1024;
        let err = read_first_sheet_bounded(&zip_bytes, expand_caps).unwrap_err();
        assert_eq!(err.code(), codes::EXPANDS_TOO_FAR);

        let ratio_err = read_first_sheet_bounded(&zip_bytes, test_caps()).unwrap_err();
        assert_eq!(ratio_err.code(), codes::COMPRESSION_RATIO);
    }

    #[test]
    fn rejects_ole2_protected_workbook_and_doctype_xxe() {
        let ole2 = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
        let err = read_first_sheet_bounded(&ole2, test_caps()).unwrap_err();
        assert_eq!(err.code(), codes::PROTECTED);

        let xxe_sheet = br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
        let err = read_first_sheet_bounded(&minimal_xlsx(xxe_sheet), test_caps()).unwrap_err();
        assert_eq!(err.code(), codes::CORRUPT);
    }

    #[test]
    fn preserves_exact_physical_row_numbers_and_formats_excel_dates_and_times() {
        let styles = br#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <cellXfs count="4">
    <xf numFmtId="0"/>
    <xf numFmtId="14" applyNumberFormat="1"/>
    <xf numFmtId="21" applyNumberFormat="1"/>
    <xf numFmtId="22" applyNumberFormat="1"/>
  </cellXfs>
</styleSheet>"#;
        let workbook = br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
        let rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;
        let sheet = br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <dimension ref="A1:D5"/>
  <sheetData>
    <row r="1">
      <c r="A1" t="inlineStr"><is><t>employee_number</t></is></c>
      <c r="B1" t="inlineStr"><is><t>work_date</t></is></c>
      <c r="C1" t="inlineStr"><is><t>clock_in</t></is></c>
      <c r="D1" t="inlineStr"><is><t>clock_out</t></is></c>
    </row>
    <row r="5">
      <c r="A5" t="inlineStr"><is><t>E-101</t></is></c>
      <c r="B5" s="1"><v>46310</v></c>
      <c r="C5" s="2"><v>0.375</v></c>
      <c r="D5" s="3"><v>46310.75</v></c>
    </row>
  </sheetData>
</worksheet>"#;
        let bytes = build_zip(&[
            (
                "xl/workbook.xml",
                0,
                workbook,
                u32::try_from(workbook.len()).unwrap(),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                0,
                rels,
                u32::try_from(rels.len()).unwrap(),
            ),
            (
                "xl/styles.xml",
                0,
                styles,
                u32::try_from(styles.len()).unwrap(),
            ),
            (
                "xl/worksheets/sheet1.xml",
                0,
                sheet,
                u32::try_from(sheet.len()).unwrap(),
            ),
        ]);

        let rows = read_first_sheet_bounded(&bytes, test_caps()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].row_number, 1);
        assert_eq!(rows[1].row_number, 5);
        assert_eq!(rows[1].cells[0], "E-101");
        assert_eq!(rows[1].cells[1], "2026-10-15");
        assert_eq!(rows[1].cells[2], "09:00:00");
        assert_eq!(rows[1].cells[3], "2026-10-15 18:00:00");
    }
}
