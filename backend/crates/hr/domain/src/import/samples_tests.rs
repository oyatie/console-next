// SPDX-License-Identifier: LicenseRef-Proprietary
use std::time::{Duration, Instant};

use super::{HEADERS, sample_text};
use crate::import::classification::employee_import_field_for_target;

const HIDDEN: Option<&str> = Some("••••");

#[test]
fn empty_cells_are_none_and_long_text_is_cut() {
    assert_eq!(sample_text("Shift", None, "  "), None);
    assert_eq!(
        sample_text("Shift", None, " Night ").as_deref(),
        Some("Night")
    );
    assert_eq!(
        sample_text("Note", None, &"y".repeat(41)),
        Some(format!("{}…", "y".repeat(40)))
    );
}

#[test]
fn registration_and_birth_columns_show_their_masks() {
    assert_eq!(
        sample_text("Column", Some("rrn"), "Night").as_deref(),
        Some("••••••-•••••••")
    );
    assert_eq!(
        sample_text("Born", Some("birth_date"), "2000-01-01").as_deref(),
        Some("••••-••-••")
    );
    for label in ["Date of Birth", "DOB"]
        .into_iter()
        .chain(HEADERS.sample_birth_fragments.iter().map(String::as_str))
    {
        assert_eq!(
            sample_text(label, None, "1990-01-01").as_deref(),
            Some("••••-••-••"),
            "{label}"
        );
    }
    // A birth-date header masks its column whatever it is mapped to.
    assert_eq!(
        sample_text("Date of Birth", Some("hire_date"), "1990-01-01").as_deref(),
        Some("••••-••-••")
    );
}

#[test]
fn a_header_that_implies_personal_data_hides_its_column() {
    let phone = employee_import_field_for_target("phone").unwrap().aliases[0];
    for (label, target) in [
        ("salary", None),
        ("Salary", Some("employee_number")),
        ("Address", None),
        ("Home Address", None),
        ("Email", None),
        ("Bank", None),
        ("Addr", None),
        ("Residence", None),
        ("Passport No.", None),
        ("Passport", None),
        (phone, Some("employee_number")),
        ("Contact", Some("phone")),
    ]
    .into_iter()
    .chain(
        HEADERS
            .sample_hidden_fragments
            .iter()
            .map(|word| (word.as_str(), None)),
    ) {
        assert_eq!(
            sample_text(label, target, "E-0001").as_deref(),
            HIDDEN,
            "{label}"
        );
    }
}

/// Registration, foreigner, phone, account, card and passport numbers, emails and long cells,
/// however they are written: hidden in any column, and in a column mapped to a format they
/// do not have whole.
#[test]
fn personal_numbers_are_hidden_however_written() {
    let masked = [
        // Registration and foreigner numbers.
        "000000-0000000",
        "000000 0000000",
        "0000000000000",
        "000000.0000000",
        "000000 . 0000000",
        "000000/0000000",
        "000000_0000000",
        "000000~0000000",
        "000000,0000000",
        "000000:0000000",
        "000000|0000000",
        "000000\u{b7}0000000",
        "000000\u{30fc}0000000",
        "000000\u{2013}0000000",
        "000000\t0000000",
        "000000\n0000000",
        "000000\u{200b}0000000",
        "0 0 0 0 0 0 - 0 0 0 0 0 0 0",
        "00 00 00 - 00 00 000",
        "\u{ff10}\u{ff10}\u{ff10}\u{ff10}\u{ff10}\u{ff10}\u{ff0d}\u{ff10}\u{ff10}\u{ff10}\u{ff10}\u{ff10}\u{ff10}\u{ff10}",
        "000000-0******",
        "000000-0######",
        "000000-0\u{d7}\u{d7}\u{d7}\u{d7}\u{d7}\u{d7}",
        "000000-0\u{25cb}\u{25cb}\u{25cb}\u{25cb}\u{25cb}\u{25cb}",
        "000000-0\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}",
        "XXXXXX-0000000",
        "xxxxxx-0000000",
        "******-0000000",
        "000000-0",
        "RRN:000000-0000000",
        "000000-000000",
        // Phones, whole, part-masked, beside words or each other.
        "010-1234-5678",
        "01012345678",
        "010 1234 5678",
        "010.1234.5678",
        "(010)1234-5678",
        "+82 10 1234 5678",
        "+82-10-1234-5678",
        "+821012345678",
        "+82 (0)10 1234 5678",
        "82-10-1234-5678",
        "010,1234,5678",
        "010\t1234\t5678",
        "010\u{b7}1234\u{b7}5678",
        "010\u{ff0d}1234\u{ff0d}5678",
        "010-1234-5678 (mobile)",
        "Tel 010-1234-5678",
        "H.P 010-1234-5678",
        "010-1234-5678, 010-8888-7777",
        "02-000-0000",
        "031-000-0000",
        "(02) 000-0000",
        "(02)000-0000",
        "+82 2 000 0000",
        "02-000-0000 ext 12",
        "000-0000",
        "1588-0000",
        "010-****-5678",
        "010-XXXX-5678",
        "010-xxxx-5678",
        "010-####-5678",
        // Emails.
        "kim@example.test",
        "kim\u{ff20}example.test",
        "kim\u{fe6b}example.test",
        "kim @ example.test",
        "kim@localhost",
        // Passports.
        "M00000000",
        "m00000000",
        "M000A0000",
        "P0000000A",
        "M 00000000",
        "AB0000000",
        "ABC0000000",
        // Accounts and cards.
        "000-000-000000",
        "000 000 000000",
        "KB 000-000-000000",
        "0000-000-000000",
        "00000-00-000000",
        "0000-0000-0000-0000",
        "0000 0000 0000 0000",
        "0000-****-****-0000",
        "A0000-000-0000",
        // Numbers that are no date, amount or code.
        "73415.000000000",
        "20240304 0930",
        "1920x1080",
        "100x200x300",
        "010,123,456",
    ];
    for text in masked {
        assert_eq!(
            sample_text("Note", None, text).as_deref(),
            HIDDEN,
            "{text:?}"
        );
        for target in ["employee_number", "hire_date", "org_unit", "company_brn"] {
            assert_eq!(
                sample_text("Note", Some(target), text).as_deref(),
                HIDDEN,
                "{target} {text:?}"
            );
        }
    }
    assert_eq!(
        sample_text("Note", None, &"a".repeat(257)).as_deref(),
        HIDDEN
    );
    // Eight bare digits are a date only when they read as one.
    for text in ["12345678", "15880000", "01012345", "99999999"] {
        assert_eq!(sample_text("Note", None, text).as_deref(), HIDDEN, "{text}");
    }
    // A mapped target's format is matched whole and strictly.
    for (target, text) in [
        ("employee_number", "0100001000"),
        ("employee_number", "10-1234-5678"),
        ("employee_number", "E-2024-000123"),
        ("hire_date", "2024-03-04 01012345678"),
        ("hire_date", "2024-03-04 010:12"),
        ("company_brn", "000-000000-00000"),
        ("company_brn", "0000000000"),
        ("org_unit", "000-0000-0000"),
        // Eleven and twelve digits are no employee number; seven digits are no unit or job code.
        ("employee_number", "821012345678"),
        ("employee_number", "100000000000"),
        ("employee_number", "10000000000"),
        ("org_unit", "CC10001000"),
        ("org_unit", "D1000000"),
        ("job", "AB0000000"),
    ] {
        assert_eq!(
            sample_text("Column", Some(target), text).as_deref(),
            HIDDEN,
            "{target} {text}"
        );
    }
}

#[test]
fn short_text_dates_amounts_and_target_formats_are_shown() {
    for text in [
        "Max Kim",
        "Alex X",
        "Night shift",
        "D-001",
        "E-0001",
        "10030",
        "98.03.02",
        "3x3",
        "3,500,000",
        "1,234,567,890",
        "-1,200.50",
        "2024-03-04",
        "2024.03.04",
        "20240304",
        "2024-03-04 09:30",
        "2024-03-04T09:30:00",
        "2024/03/04 09:30:00.000",
        "2024-03-04 9:30 AM",
        "2024.03.04 09:30",
        "2024-03-04~2025-03-03",
        "2024.03.04 ~ 2025.03.03",
        "2024-03-04 - 2025-03-03",
        "2024/03/04-2025/03/03",
        "2024-03-04\u{2013}2025-03-03",
    ] {
        assert_eq!(
            sample_text("Note", None, text).as_deref(),
            Some(text),
            "{text}"
        );
    }
    for (target, text) in [
        ("employee_number", "2024030001"),
        ("employee_number", "E-2024030001"),
        ("employee_number", "EMP_20240001"),
        // Accepted: ten bare digits cannot be told from a mobile number that lost its 0, and
        // letters then digits cannot be told from a passport number.
        ("employee_number", "1012345678"),
        ("employee_number", "M10000000"),
        ("employee_number", "AB1000000"),
        ("company_brn", "000-00-00000"),
        ("org_unit", "CC100010"),
        ("org_unit", "D-100010"),
        ("job", "JOB_100010"),
        ("hire_date", "2024-03-04 09:30:00"),
    ] {
        assert_eq!(
            sample_text("Column", Some(target), text).as_deref(),
            Some(text),
            "{target} {text}"
        );
    }
}

/// A cell is read in time linear in its length: a long one is hidden unread, and the longest
/// one read is checked at once.
#[test]
fn a_long_cell_is_answered_in_milliseconds() {
    for text in [
        "\u{2167}".repeat(200_000),
        "1".repeat(200_000),
        "1x".repeat(100_000),
        "2024-03-04 ".repeat(20_000),
        "-".repeat(256),
        "2024-".repeat(51),
        "\u{2167}".repeat(256),
        "\u{fdfa}".repeat(256),
    ] {
        let started = Instant::now();
        let sample = sample_text("Note", None, &text);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{} chars took {:?}",
            text.chars().count(),
            started.elapsed()
        );
        assert!(sample.is_some());
    }
}
