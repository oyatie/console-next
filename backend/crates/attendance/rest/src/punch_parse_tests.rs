// SPDX-License-Identifier: LicenseRef-Proprietary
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
    let (rows, errs, _) = parse_punch_bytes("punches.csv", csv.as_bytes()).unwrap();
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
fn refuses_swapped_explicit_timestamps_while_wrapping_bare_overnight_hh_mm() {
    let csv = "employee_number,work_date,clock_in,clock_out\n\
               E-101,2026-10-15,2026-10-15T18:00:00+09:00,2026-10-15T09:00:00+09:00\n\
               E-102,2026-10-15,2026-10-15 18:00,2026-10-15 09:00\n\
               E-103,2026-10-15,2026-10-15T09:00:00+09:00,2026-10-15T09:00:00+09:00\n\
               E-104,2026-10-15,22:00,06:00\n\
               E-105,2026-10-15,22:00,06:00+\n";
    let (rows, errs, _) = parse_punch_bytes("overnight.csv", csv.as_bytes()).unwrap();
    assert_eq!(
        errs.len(),
        3,
        "expected 3 swapped/equal explicit errors: {errs:?}"
    );
    assert_eq!(errs[0].row_number, 2);
    assert_eq!(errs[0].code, "invalid_clock_out");
    assert_eq!(errs[1].row_number, 3);
    assert_eq!(errs[1].code, "invalid_clock_out");
    assert_eq!(errs[2].row_number, 4);
    assert_eq!(errs[2].code, "invalid_clock_out");

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].employee_number.as_deref(), Some("E-104"));
    assert_eq!(rows[0].clock_in_minutes, 1320);
    assert_eq!(rows[0].clock_out_minutes, Some(1800));
    assert_eq!(rows[1].employee_number.as_deref(), Some("E-105"));
    assert_eq!(rows[1].clock_in_minutes, 1320);
    assert_eq!(rows[1].clock_out_minutes, Some(1800));
}

#[test]
fn blank_line_csv_preserves_exact_1_based_physical_line_numbers() {
    let csv = "\n\
               employee_number,work_date,clock_in,clock_out\n\
               \n\
               E-101,2026-10-15,09:00,18:00\n\
               \n\
               E-102,not-a-date,09:00,18:00\n";
    let (rows, errs, _) = parse_punch_bytes("spaced.csv", csv.as_bytes()).unwrap();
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
    let (rows, errs, _) = parse_punch_bytes("device.xlsx", &bytes).unwrap();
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
    let ko_header: String = [0xC0ACu32, 0xBC88]
        .into_iter()
        .filter_map(char::from_u32)
        .collect();
    let localized_case =
        format!("{ko_header},work_date,clock_in,clock_out\nE-101,2026-10-15,09:00,18:00\n");
    let aliased_cases = [
        "empno,date,in_time,out_time\nE-101,2026-10-15,09:00,18:00\n",
        "emp_id,work_date,clock_in,clock_out\n00000000-0000-0000-0000-000000000001,2026-10-15,09:00,18:00\n",
        localized_case.as_str(),
        "Employee_Number,Work_Date,Clock_In,Clock_Out\nE-101,2026-10-15,09:00,18:00\n",
        "employee number,work date,clock in,clock out\nE-101,2026-10-15,09:00,18:00\n",
    ];
    for csv in aliased_cases {
        let err = parse_punch_bytes("aliased.csv", csv.as_bytes()).unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err.code, "headings_missing");
    }

    let bom_canonical =
        "\u{feff}employee_number,work_date,clock_in,clock_out\nE-101,2026-10-15,09:00,18:00\n";
    let (rows, errs, _) = parse_punch_bytes("canonical.csv", bom_canonical.as_bytes()).unwrap();
    assert!(errs.is_empty());
    assert_eq!(rows.len(), 1);
}
