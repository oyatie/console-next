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
    employee_name: Option<usize>,
    work_date: Option<usize>,
    clock_in: Option<usize>,
    clock_out: Option<usize>,
    unread: Vec<String>,
}

fn map_headers(headers: &[String]) -> Result<ColumnMap, PunchParseError> {
    let mut map = ColumnMap::default();
    for (idx, h) in headers.iter().enumerate() {
        let heading = h.trim_start_matches('\u{feff}').trim();
        let slot = match heading {
            "" => continue,
            "employee_id" => &mut map.employee_id,
            "employee_number" => &mut map.employee_number,
            "employee_name" => &mut map.employee_name,
            "work_date" => &mut map.work_date,
            "clock_in" => &mut map.clock_in,
            "clock_out" => &mut map.clock_out,
            _ => {
                map.unread.push(heading.to_owned());
                continue;
            }
        };
        if slot.replace(idx).is_some() {
            let msg = format!("heading {heading} is there more than once");
            return Err(PunchParseError::new(UNPROC, "heading_repeated", msg));
        }
    }
    let has_emp = map.employee_id.is_some() || map.employee_number.is_some();
    if has_emp && map.work_date.is_some() && map.clock_in.is_some() {
        return Ok(map);
    }
    let msg = format!(
        "missing required headers: expected (employee_number or employee_id), work_date, clock_in; not read: {}",
        map.unread.join(", ")
    );
    Err(PunchParseError::new(UNPROC, "headings_missing", msg))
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
/// `(kst_minutes_from_work_date_midnight, has_explicit_date_or_offset)`.
pub(crate) fn parse_kst_minutes_detail(
    raw: &str,
    work_date: Date,
    is_out: bool,
) -> Option<(u16, bool)> {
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
        return u16::try_from(mins)
            .ok()
            .filter(|&m| m <= 2880)
            .map(|m| (m, true));
    }

    let (mut day_offset, mut time_part, mut has_explicit_date) = (0i64, s, false);
    if let Some((d, rest)) = s
        .split_once([' ', 'T'])
        .and_then(|(date_part, rest)| Some((parse_work_date(date_part)?, rest)))
    {
        day_offset = (d - work_date).whole_days();
        if !(0..=1).contains(&day_offset) {
            return None;
        }
        has_explicit_date = true;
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
    let explicit = has_explicit_date || next_day_flag || hour >= 24;
    (total <= 2880).then_some((total, explicit))
}

fn parse_data_row(
    row: &WorkbookRow,
    cols: &ColumnMap,
) -> Result<Option<ParsedPunchRow>, Box<PunchImportRowError>> {
    if row.cells.iter().all(|c| c.trim().is_empty()) {
        return Ok(None);
    }
    let r = row.row_number;
    let cell = |i: Option<usize>| {
        i.and_then(|k| row.cells.get(k))
            .map_or("", String::as_str)
            .trim()
    };
    let text = |i: Option<usize>| Some(cell(i).to_owned()).filter(|s| !s.is_empty());
    let employee_number = text(cols.employee_number);
    let employee_name = text(cols.employee_name);
    let fail = |code: &str, msg: &str| {
        Box::new(PunchImportRowError {
            row_number: r,
            source_rows: vec![r],
            code: code.to_owned(),
            message: msg.to_owned(),
            employee_number: employee_number.clone(),
            employee_name: employee_name.clone(),
            person: None,
        })
    };
    let employee_id = match cell(cols.employee_id) {
        "" => None,
        s => Some(
            Uuid::parse_str(s)
                .map_err(|_| fail("invalid_employee_id", "employee_id must be a valid UUID"))?,
        ),
    };
    if employee_id.is_none() && employee_number.is_none() {
        return Err(fail(
            "employee_missing",
            "row must contain employee_id or employee_number",
        ));
    }
    let work_date = parse_work_date(cell(cols.work_date))
        .ok_or_else(|| fail("invalid_work_date", "work_date must be YYYY-MM-DD"))?;
    let (clock_in_minutes, _) = parse_kst_minutes_detail(cell(cols.clock_in), work_date, false)
        .ok_or_else(|| {
            fail(
                "invalid_clock_in",
                "clock_in must be HH:MM or KST ISO timestamp",
            )
        })?;
    let clock_out_minutes = match cell(cols.clock_out) {
        "" => None,
        out_raw => {
            let (mut out, explicit_out) = parse_kst_minutes_detail(out_raw, work_date, true)
                .ok_or_else(|| {
                    fail(
                        "invalid_clock_out",
                        "clock_out must be HH:MM or KST ISO timestamp",
                    )
                })?;
            if out <= clock_in_minutes {
                if explicit_out {
                    return Err(fail(
                        "invalid_clock_out",
                        "clock_out must be after clock_in when an explicit date or offset is given",
                    ));
                }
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
        employee_name,
        work_date,
        clock_in_minutes,
        clock_out_minutes,
    }))
}

/// The rows read, the rows that could not be, and the headings that are not read.
type Parsed = (Vec<ParsedPunchRow>, Vec<PunchImportRowError>, Vec<String>);

fn parse_table(rows: &[WorkbookRow]) -> Result<Parsed, PunchParseError> {
    let Some((header_row, data_rows)) = rows.split_first() else {
        return Err(PunchParseError::validation("file is empty"));
    };
    let cols = map_headers(&header_row.cells)?;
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
            Err(e) => errors.push(*e),
        }
    }
    Ok((parsed, errors, cols.unread))
}

pub(crate) fn parse_punch_bytes(filename: &str, bytes: &[u8]) -> Result<Parsed, PunchParseError> {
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
#[path = "punch_parse_tests.rs"]
mod tests;
