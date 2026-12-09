// SPDX-License-Identifier: LicenseRef-Proprietary
//! Parses CSV and XLSX device punch files into integer-minute KST rows.

use std::io::Cursor;

use console_attendance_application::punch_import::{ParsedPunchRow, PunchImportRowError};
use console_platform_excel::umya_spreadsheet;
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime, UtcOffset};
use uuid::Uuid;

pub(crate) const MAX_IMPORT_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const MAX_IMPORT_ROWS: usize = 10_000;

#[derive(Default)]
struct ColumnMap {
    employee_id: Option<usize>,
    employee_number: Option<usize>,
    work_date: Option<usize>,
    clock_in: Option<usize>,
    clock_out: Option<usize>,
}

fn normalize_header(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('\u{feff}')
        .to_ascii_lowercase()
        .replace([' ', '-', '_'], "")
}

fn map_headers(headers: &[String]) -> Option<ColumnMap> {
    let mut map = ColumnMap::default();
    for (idx, h) in headers.iter().enumerate() {
        let key = normalize_header(h);
        match key.as_str() {
            "employeeid" | "empid" => map.employee_id = Some(idx),
            "employeenumber" | "empno" | "사번" | "직원번호" => {
                map.employee_number = Some(idx)
            }
            "workdate" | "date" | "근무일" | "일자" => map.work_date = Some(idx),
            "clockin" | "in" | "intime" | "출근" | "출근시각" | "출근시간" => {
                map.clock_in = Some(idx);
            }
            "clockout" | "out" | "outtime" | "퇴근" | "퇴근시각" | "퇴근시간" => {
                map.clock_out = Some(idx);
            }
            _ => {}
        }
    }
    if (map.employee_id.is_some() || map.employee_number.is_some())
        && map.work_date.is_some()
        && map.clock_in.is_some()
    {
        Some(map)
    } else {
        None
    }
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(ch);
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == ',' {
            fields.push(current.trim().to_owned());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    fields.push(current.trim().to_owned());
    fields
}

fn parse_work_date(raw: &str) -> Option<Date> {
    let cleaned = raw.trim().replace(['/', '.'], "-");
    Date::parse(
        &cleaned,
        time::macros::format_description!("[year]-[month]-[day]"),
    )
    .ok()
}

/// Parses `HH:MM`, `HH:MM:SS`, `YYYY-MM-DD HH:MM`, or RFC3339 timestamps into
/// integer KST minutes relative to `work_date` (`0..=2880`).
pub(crate) fn parse_kst_minutes(raw: &str, work_date: Date, is_out: bool) -> Option<u16> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = OffsetDateTime::parse(s, &Rfc3339) {
        let kst = UtcOffset::from_hms(9, 0, 0).ok()?;
        let local = dt.to_offset(kst);
        let diff = (local.date() - work_date).whole_days();
        if !(0..=1).contains(&diff) {
            return None;
        }
        let mins = diff * 1440 + i64::from(local.hour()) * 60 + i64::from(local.minute());
        return u16::try_from(mins).ok().filter(|&m| m <= 2880);
    }

    let (day_offset, time_part) = if let Some((date_part, rest)) = s.split_once([' ', 'T']) {
        if let Some(d) = parse_work_date(date_part) {
            let diff = (d - work_date).whole_days();
            if !(0..=1).contains(&diff) {
                return None;
            }
            (diff, rest)
        } else {
            (0, s)
        }
    } else {
        (0, s)
    };

    let next_day_flag = time_part.ends_with('+');
    let clean = time_part.trim_end_matches('+');
    let mut parts = clean.split(':');
    let hour: u16 = parts.next()?.parse().ok()?;
    let minute: u16 = parts.next()?.parse().ok()?;
    if minute >= 60 {
        return None;
    }
    let extra_day = if next_day_flag || day_offset == 1 {
        1440u16
    } else {
        0u16
    };
    let total = if is_out && extra_day == 0 && hour <= 48 {
        hour.checked_mul(60)?.checked_add(minute)?
    } else if hour < 24 {
        extra_day
            .checked_add(hour.checked_mul(60)?)?
            .checked_add(minute)?
    } else {
        return None;
    };
    (total <= 2880).then_some(total)
}

fn cell_at(row: &[String], idx: Option<usize>) -> &str {
    idx.and_then(|i| row.get(i))
        .map_or("", String::as_str)
        .trim()
}

fn parse_table(
    rows: &[Vec<String>],
) -> Result<(Vec<ParsedPunchRow>, Vec<PunchImportRowError>), String> {
    let Some(header_row) = rows.first() else {
        return Err("file is empty".into());
    };
    let Some(cols) = map_headers(header_row) else {
        return Err(
            "missing required headers: expected (employee_number or employee_id), work_date, clock_in"
                .into(),
        );
    };
    if rows.len().saturating_sub(1) > MAX_IMPORT_ROWS {
        return Err(format!("file exceeds maximum {MAX_IMPORT_ROWS} rows"));
    }

    let mut parsed = Vec::new();
    let mut errors = Vec::new();

    for (idx, row) in rows.iter().skip(1).enumerate() {
        let row_number = idx + 2;
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let emp_id_str = cell_at(row, cols.employee_id);
        let emp_num_str = cell_at(row, cols.employee_number);
        let employee_id = if emp_id_str.is_empty() {
            None
        } else {
            match Uuid::parse_str(emp_id_str) {
                Ok(id) => Some(id),
                Err(_) => {
                    errors.push(PunchImportRowError {
                        row_number,
                        code: "invalid_employee_id".into(),
                        message: "employee_id must be a valid UUID".into(),
                    });
                    continue;
                }
            }
        };
        let employee_number = (!emp_num_str.is_empty()).then(|| emp_num_str.to_owned());
        if employee_id.is_none() && employee_number.is_none() {
            errors.push(PunchImportRowError {
                row_number,
                code: "employee_missing".into(),
                message: "row must contain employee_id or employee_number".into(),
            });
            continue;
        }

        let Some(work_date) = parse_work_date(cell_at(row, cols.work_date)) else {
            errors.push(PunchImportRowError {
                row_number,
                code: "invalid_work_date".into(),
                message: "work_date must be YYYY-MM-DD".into(),
            });
            continue;
        };
        let Some(clock_in_minutes) =
            parse_kst_minutes(cell_at(row, cols.clock_in), work_date, false)
        else {
            errors.push(PunchImportRowError {
                row_number,
                code: "invalid_clock_in".into(),
                message: "clock_in must be HH:MM or KST ISO timestamp".into(),
            });
            continue;
        };
        let out_raw = cell_at(row, cols.clock_out);
        let clock_out_minutes = if out_raw.is_empty() {
            None
        } else {
            let Some(mut out_min) = parse_kst_minutes(out_raw, work_date, true) else {
                errors.push(PunchImportRowError {
                    row_number,
                    code: "invalid_clock_out".into(),
                    message: "clock_out must be HH:MM or KST ISO timestamp".into(),
                });
                continue;
            };
            if out_min <= clock_in_minutes {
                out_min = out_min.saturating_add(1440);
            }
            if out_min > 2880 || out_min <= clock_in_minutes {
                errors.push(PunchImportRowError {
                    row_number,
                    code: "invalid_clock_out".into(),
                    message: "clock_out must be after clock_in within 48 hours".into(),
                });
                continue;
            }
            Some(out_min)
        };

        parsed.push(ParsedPunchRow {
            row_number,
            employee_id,
            employee_number,
            work_date,
            clock_in_minutes,
            clock_out_minutes,
        });
    }
    Ok((parsed, errors))
}

pub(crate) fn parse_punch_bytes(
    filename: &str,
    bytes: &[u8],
) -> Result<(Vec<ParsedPunchRow>, Vec<PunchImportRowError>), String> {
    if bytes.is_empty() {
        return Err("uploaded file is empty".into());
    }
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err("uploaded file exceeds 16 MiB limit".into());
    }
    let is_xlsx =
        filename.to_ascii_lowercase().ends_with(".xlsx") || bytes.starts_with(b"PK\x03\x04");
    if is_xlsx {
        let book = umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(bytes), true)
            .map_err(|err| format!("invalid xlsx workbook: {err}"))?;
        let sheet = book
            .sheet(0)
            .map_err(|_| "workbook has no worksheet".to_owned())?;
        let (max_col, max_row) = sheet.highest_column_and_row();
        if max_row == 0 || max_col == 0 {
            return Err("worksheet is empty".into());
        }
        let mut table = Vec::with_capacity(usize::try_from(max_row).unwrap_or(0));
        for y in 1..=max_row {
            let mut row = Vec::with_capacity(usize::try_from(max_col).unwrap_or(0));
            for x in 1..=max_col {
                let val = sheet
                    .cell((x, y))
                    .map(|c| c.value().to_string())
                    .unwrap_or_default();
                row.push(val);
            }
            table.push(row);
        }
        return parse_table(&table);
    }

    let text = std::str::from_utf8(bytes).map_err(|_| "CSV file must be valid UTF-8".to_owned())?;
    let table: Vec<Vec<String>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(parse_csv_line)
        .collect();
    parse_table(&table)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(rows[0].clock_in_minutes, 545);
        assert_eq!(rows[0].clock_out_minutes, Some(1100));
        assert_eq!(rows[1].work_date, date!(2026 - 10 - 15));
        assert_eq!(rows[1].clock_in_minutes, 1320);
        assert_eq!(rows[1].clock_out_minutes, Some(1800));
        assert_eq!(rows[2].clock_in_minutes, 530);
        assert_eq!(rows[2].clock_out_minutes, None);
    }

    #[test]
    fn parses_xlsx_workbook_bytes_cleanly() {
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
        assert_eq!(rows[0].employee_number.as_deref(), Some("E-201"));
        assert_eq!(rows[0].clock_in_minutes, 540);
        assert_eq!(rows[0].clock_out_minutes, Some(1170));
    }
}
