// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bounded streaming CSV and XLSX punch file parser into integer-minute KST rows.

use axum::http::StatusCode;
use console_attendance_application::punch_import::{ParsedPunchRow, PunchImportRowError};
use console_platform_excel::{
    WorkbookCaps, WorkbookRow, guard::codes as excel_codes, read_first_sheet_bounded,
};
use time::{Date, OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::punch_import::PunchParseError;

pub(crate) const MAX_IMPORT_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_IMPORT_ROWS: usize = 10_000;
pub(crate) const MAX_IMPORT_COLS: usize = 64;
const OLE2_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const UNPROC: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

pub(crate) const PUNCH_WORKBOOK_CAPS: WorkbookCaps = WorkbookCaps {
    max_upload_bytes: MAX_IMPORT_BYTES,
    max_entries: 128,
    max_expanded_bytes: 32 * 1024 * 1024,
    max_ratio: 100,
    max_rows: MAX_IMPORT_ROWS + 1,
    max_cols: MAX_IMPORT_COLS,
    max_grid_cells: 640_064,
    max_cells: 200_000,
};

#[derive(Default)]
struct ColumnMap {
    employee_id: Option<usize>,
    employee_number: Option<usize>,
    work_date: Option<usize>,
    clock_in: Option<usize>,
    clock_out: Option<usize>,
}

fn map_headers(headers: &[String]) -> Option<ColumnMap> {
    let mut map = ColumnMap::default();
    for (idx, h) in headers.iter().enumerate() {
        let key = h.trim_start_matches('\u{feff}').trim();
        match key {
            "employee_id" => map.employee_id = Some(idx),
            "employee_number" => map.employee_number = Some(idx),
            "work_date" => map.work_date = Some(idx),
            "clock_in" => map.clock_in = Some(idx),
            "clock_out" => map.clock_out = Some(idx),
            _ => {}
        }
    }
    let has_emp = map.employee_id.is_some() || map.employee_number.is_some();
    (has_emp && map.work_date.is_some() && map.clock_in.is_some()).then_some(map)
}

fn parse_csv_line(line: &str, row_number: usize) -> Result<Vec<String>, PunchParseError> {
    let (mut fields, mut current, mut in_quotes) = (Vec::new(), String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match (in_quotes, ch) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                current.push('"');
            }
            (true, '"') => in_quotes = false,
            (false, '"') => in_quotes = true,
            (false, ',') => {
                if fields.len() + 1 >= MAX_IMPORT_COLS {
                    let msg = format!("row {row_number} exceeds maximum {MAX_IMPORT_COLS} columns");
                    return Err(PunchParseError::new(
                        UNPROC,
                        excel_codes::GRID_TOO_LARGE,
                        msg,
                    ));
                }
                fields.push(current.trim().to_owned());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    fields.push(current.trim().to_owned());
    Ok(fields)
}

fn parse_work_date(raw: &str) -> Option<Date> {
    let cleaned = raw.trim().replace(['/', '.'], "-");
    Date::parse(
        &cleaned,
        time::macros::format_description!("[year]-[month]-[day]"),
    )
    .ok()
}

/// Parses `HH:MM`, `HH:MM:SS`, `YYYY-MM-DD HH:MM[:SS]`, or RFC3339 timestamps into
/// integer KST minutes relative to `work_date` (`0..=2880`).
pub(crate) fn parse_kst_minutes(raw: &str, work_date: Date, is_out: bool) -> Option<u16> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = OffsetDateTime::parse(s, &Rfc3339) {
        let local = dt.to_offset(UtcOffset::from_hms(9, 0, 0).ok()?);
        let diff = (local.date() - work_date).whole_days();
        let mins = (0..=1)
            .contains(&diff)
            .then_some(diff * 1440 + i64::from(local.hour()) * 60 + i64::from(local.minute()))?;
        return u16::try_from(mins).ok().filter(|&m| m <= 2880);
    }

    let (mut day_offset, mut time_part) = (0i64, s);
    if let Some((d, rest)) = s
        .split_once([' ', 'T'])
        .and_then(|(date_part, rest)| Some((parse_work_date(date_part)?, rest)))
    {
        day_offset = (d - work_date).whole_days();
        if !(0..=1).contains(&day_offset) {
            return None;
        }
        time_part = rest;
    }

    let next_day_flag = time_part.ends_with('+');
    let mut parts = time_part.trim_end_matches('+').split(':');
    let (hour, minute): (u16, u16) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    if minute >= 60 {
        return None;
    }
    let extra = u16::from(next_day_flag || day_offset == 1) * 1440;
    let total = if is_out && extra == 0 && hour <= 48 {
        hour.checked_mul(60)?.checked_add(minute)?
    } else if hour < 24 {
        extra.checked_add(hour * 60)?.checked_add(minute)?
    } else {
        return None;
    };
    (total <= 2880).then_some(total)
}

fn parse_data_row(
    row: &WorkbookRow,
    cols: &ColumnMap,
) -> Result<Option<ParsedPunchRow>, PunchImportRowError> {
    if row.cells.iter().all(|c| c.trim().is_empty()) {
        return Ok(None);
    }
    let r = row.row_number;
    let cell = |i: Option<usize>| {
        i.and_then(|k| row.cells.get(k))
            .map_or("", String::as_str)
            .trim()
    };
    let fail = |code: &str, msg: &str| PunchImportRowError {
        row_number: r,
        source_rows: vec![r],
        code: code.to_owned(),
        message: msg.to_owned(),
    };
    let employee_id = match cell(cols.employee_id) {
        "" => None,
        s => Some(
            Uuid::parse_str(s)
                .map_err(|_| fail("invalid_employee_id", "employee_id must be a valid UUID"))?,
        ),
    };
    let emp_num = cell(cols.employee_number);
    let employee_number = (!emp_num.is_empty()).then(|| emp_num.to_owned());
    if employee_id.is_none() && employee_number.is_none() {
        return Err(fail(
            "employee_missing",
            "row must contain employee_id or employee_number",
        ));
    }
    let work_date = parse_work_date(cell(cols.work_date))
        .ok_or_else(|| fail("invalid_work_date", "work_date must be YYYY-MM-DD"))?;
    let clock_in_minutes =
        parse_kst_minutes(cell(cols.clock_in), work_date, false).ok_or_else(|| {
            fail(
                "invalid_clock_in",
                "clock_in must be HH:MM or KST ISO timestamp",
            )
        })?;
    let clock_out_minutes = match cell(cols.clock_out) {
        "" => None,
        out_raw => {
            let mut out = parse_kst_minutes(out_raw, work_date, true).ok_or_else(|| {
                fail(
                    "invalid_clock_out",
                    "clock_out must be HH:MM or KST ISO timestamp",
                )
            })?;
            if out <= clock_in_minutes {
                out = out.saturating_add(1440);
            }
            if out > 2880 || out <= clock_in_minutes {
                return Err(fail(
                    "invalid_clock_out",
                    "clock_out must be after clock_in within 48 hours",
                ));
            }
            Some(out)
        }
    };
    Ok(Some(ParsedPunchRow {
        row_number: r,
        employee_id,
        employee_number,
        work_date,
        clock_in_minutes,
        clock_out_minutes,
    }))
}

fn parse_table(
    rows: &[WorkbookRow],
) -> Result<(Vec<ParsedPunchRow>, Vec<PunchImportRowError>), PunchParseError> {
    let Some((header_row, data_rows)) = rows.split_first() else {
        return Err(PunchParseError::validation("file is empty"));
    };
    let Some(cols) = map_headers(&header_row.cells) else {
        return Err(PunchParseError::validation(
            "missing required headers: expected (employee_number or employee_id), work_date, clock_in",
        ));
    };
    if data_rows.len() > MAX_IMPORT_ROWS {
        return Err(PunchParseError::validation(format!(
            "file exceeds maximum {MAX_IMPORT_ROWS} rows"
        )));
    }
    let (mut parsed, mut errors) = (Vec::new(), Vec::new());
    for row in data_rows {
        match parse_data_row(row, &cols) {
            Ok(Some(p)) => parsed.push(p),
            Ok(None) => {}
            Err(e) => errors.push(e),
        }
    }
    Ok((parsed, errors))
}

pub(crate) fn parse_punch_bytes(
    filename: &str,
    bytes: &[u8],
) -> Result<(Vec<ParsedPunchRow>, Vec<PunchImportRowError>), PunchParseError> {
    if bytes.is_empty() {
        return Err(PunchParseError::validation("uploaded file is empty"));
    }
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(PunchParseError::too_large());
    }
    let is_xlsx = filename.to_ascii_lowercase().ends_with(".xlsx")
        || bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(&OLE2_MAGIC);
    if is_xlsx {
        let rows = read_first_sheet_bounded(bytes, PUNCH_WORKBOOK_CAPS)
            .map_err(PunchParseError::from_workbook)?;
        return parse_table(&rows);
    }

    let text = std::str::from_utf8(bytes)
        .map_err(|_| PunchParseError::validation("CSV file must be valid UTF-8"))?;
    let mut rows = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if rows.len() > MAX_IMPORT_ROWS {
            return Err(PunchParseError::validation(format!(
                "file exceeds maximum {MAX_IMPORT_ROWS} rows"
            )));
        }
        rows.push(WorkbookRow {
            row_number: idx + 1,
            cells: parse_csv_line(line, idx + 1)?,
        });
    }
    parse_table(&rows)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use console_platform_excel::umya_spreadsheet;
    use time::macros::date;

    #[test]
    fn parses_csv_with_kst_timestamps_and_overnight_shift() {
        let csv = "employee_number,work_date,clock_in,clock_out\n\
                   E-101,2026-10-15,09:05,18:20\n\
                   E-102,2026-10-15,2026-10-15T22:00:00+09:00,2026-10-16T06:00:00+09:00\n\
                   E-103,2026-10-15,08:50,\n";
        let (rows, errs) = parse_punch_bytes("punches.csv", csv.as_bytes()).unwrap();
        assert!(errs.is_empty());
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].row_number, 2);
        assert_eq!(rows[0].clock_in_minutes, 545);
        assert_eq!(rows[0].clock_out_minutes, Some(1100));
        assert_eq!(rows[1].row_number, 3);
        assert_eq!(rows[1].work_date, date!(2026 - 10 - 15));
        assert_eq!(rows[1].clock_in_minutes, 1320);
        assert_eq!(rows[1].clock_out_minutes, Some(1800));
        assert_eq!(rows[2].row_number, 4);
        assert_eq!(rows[2].clock_in_minutes, 530);
        assert_eq!(rows[2].clock_out_minutes, None);
    }

    #[test]
    fn blank_line_csv_preserves_exact_1_based_physical_line_numbers() {
        let csv = "\n\
                   employee_number,work_date,clock_in,clock_out\n\
                   \n\
                   E-101,2026-10-15,09:00,18:00\n\
                   \n\
                   E-102,not-a-date,09:00,18:00\n";
        let (rows, errs) = parse_punch_bytes("spaced.csv", csv.as_bytes()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].row_number, 4);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].row_number, 6);
        assert_eq!(errs[0].source_rows, vec![6]);
        assert_eq!(errs[0].code, "invalid_work_date");
    }

    #[test]
    fn rejects_wide_csv_lines_and_oversized_files() {
        let wide_header = format!(
            "employee_number,work_date,clock_in{}",
            ",x".repeat(MAX_IMPORT_COLS)
        );
        let err = parse_punch_bytes("wide.csv", wide_header.as_bytes()).unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err.code, excel_codes::GRID_TOO_LARGE);

        let oversized = vec![b'a'; MAX_IMPORT_BYTES + 1];
        let err = parse_punch_bytes("huge.csv", &oversized).unwrap_err();
        assert_eq!(err.status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(err.code, "payload_too_large");
        assert!(err.message.contains("8 MiB"));
    }

    #[test]
    fn parses_xlsx_workbook_bytes_via_bounded_streaming_reader() {
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.sheet_mut(0).unwrap();
        let data = [
            ["employee_number", "work_date", "clock_in", "clock_out"],
            ["E-201", "2026-10-16", "09:00", "19:30"],
        ];
        for (r, row) in data.iter().enumerate() {
            for (c, val) in row.iter().enumerate() {
                sheet
                    .cell_mut((u32::try_from(c + 1).unwrap(), u32::try_from(r + 1).unwrap()))
                    .set_value_string(*val);
            }
        }
        let mut bytes = Vec::new();
        umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes).unwrap();
        let (rows, errs) = parse_punch_bytes("device.xlsx", &bytes).unwrap();
        assert!(errs.is_empty());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].row_number, 2);
        assert_eq!(rows[0].employee_number.as_deref(), Some("E-201"));
        assert_eq!(rows[0].clock_in_minutes, 540);
        assert_eq!(rows[0].clock_out_minutes, Some(1170));
    }

    #[test]
    fn rejects_ole2_protected_workbook_with_stable_code() {
        let mut ole2 = OLE2_MAGIC.to_vec();
        ole2.extend_from_slice(&[0u8; 32]);
        let err = parse_punch_bytes("locked.xlsx", &ole2).unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err.code, excel_codes::PROTECTED);
    }

    #[test]
    fn rejects_aliased_and_non_canonical_headers() {
        let aliased_cases = [
            "empno,date,in_time,out_time\nE-101,2026-10-15,09:00,18:00\n",
            "emp_id,work_date,clock_in,clock_out\n00000000-0000-0000-0000-000000000001,2026-10-15,09:00,18:00\n",
            "사번,근무일,출근시각,퇴근시각\nE-101,2026-10-15,09:00,18:00\n",
            "Employee_Number,Work_Date,Clock_In,Clock_Out\nE-101,2026-10-15,09:00,18:00\n",
            "employee number,work date,clock in,clock out\nE-101,2026-10-15,09:00,18:00\n",
        ];
        for csv in aliased_cases {
            let err = parse_punch_bytes("aliased.csv", csv.as_bytes()).unwrap_err();
            assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(err.code, "validation");
        }

        let bom_canonical =
            "\u{feff}employee_number,work_date,clock_in,clock_out\nE-101,2026-10-15,09:00,18:00\n";
        let (rows, errs) = parse_punch_bytes("canonical.csv", bom_canonical.as_bytes()).unwrap();
        assert!(errs.is_empty());
        assert_eq!(rows.len(), 1);
    }
}
