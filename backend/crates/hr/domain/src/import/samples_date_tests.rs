// SPDX-License-Identifier: LicenseRef-Proprietary
use super::sample_text;
use crate::import::cells::KOREAN_DATE_MARKERS;

const HIDDEN: Option<&str> = Some("••••");

/// `year`, `month` and `day` each followed by its Korean marker.
fn korean_date(year: &str, month: &str, day: &str) -> String {
    let [y, m, d] = KOREAN_DATE_MARKERS;
    format!("{year}{y} {month}{m} {day}{d}")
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
        "2024-03-04T09:30",
        "2024.03.04 09:30",
        "2024-02-29",
        "20240229",
        "2024-02-29 23:59:59",
        "2024-02-29 00:00",
        "2024-03-04~2025-03-03",
        "2024.03.04 ~ 2025.03.03",
        "2024-03-04 - 2025-03-03",
        "2024/03/04-2025/03/03",
        "2024-03-04\u{2013}2025-03-03",
        "2024-2-29",
        "2024.3.15",
        "2024/3/15",
        "2024. 2. 29.",
        "2024. 03. 04.",
        "2024. 2. 29",
        "2024-2-29 ~ 2024-3-15",
        "2024. 2. 29. ~ 2024. 3. 15.",
        "2024-02-29 9:30",
        "2024-02-29 9:30 PM",
        "2024-02-29 12:05 AM",
        "2024-02-29 09:30:00.123",
        "2024-02-29 09:30:00.000",
        "100,000,000,000",
    ] {
        assert_eq!(
            sample_text("Note", None, text).as_deref(),
            Some(text),
            "{text}"
        );
    }
    let korean = [
        korean_date("2024", "2", "29"),
        korean_date("2024", "03", "04"),
        format!(
            "{} ~ {}",
            korean_date("2024", "2", "29"),
            korean_date("2024", "3", "15")
        ),
    ];
    for text in &korean {
        assert_eq!(
            sample_text("Note", None, text).as_deref(),
            Some(text.as_str())
        );
    }
    for text in [
        korean_date("2024", "13", "01"),
        korean_date("2024", "2", "30"),
        korean_date("2024", "002", "29"),
        format!("{} 0000", korean_date("2024", "2", "29")),
    ] {
        assert_eq!(
            sample_text("Note", None, &text).as_deref(),
            HIDDEN,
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
