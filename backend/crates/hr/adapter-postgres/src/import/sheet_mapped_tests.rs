// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::panic)]

use console_hr_domain::import::detect::WorkbookMappingRequest;
use serde_json::json;

use super::tests::{grid, parse, t};
use crate::import::mask::masked_preview_values;
use crate::import::parsed::ImportRowStatus;

/// Only a column a field takes is stored: a restricted one never, and one
/// no field takes (a pay amount under any header, a header that is not the
/// field's own label) never either.
#[test]
fn only_mapped_cells_enter_a_raw_row_and_previews_mask() {
    let sheet = grid(
        "새온",
        &[
            (0, 0, t("성명")),
            (0, 1, t("근무지\n(주소)")),
            (0, 2, t("계좌번호")),
            (0, 3, t("퇴직금 중간정산일")),
            (0, 4, t("메모")),
            (0, 5, t("기본급")),
            (0, 6, t("국적")),
            (1, 0, t("홍길동")),
            (1, 1, t("서울")),
            (1, 2, t("123-456")),
            (1, 3, t("2025-12-31")),
            (1, 4, t("현장 배치")),
            (1, 5, t("2500000")),
            (1, 6, t("대한민국")),
            (2, 2, t("빈 이름 원천 행")),
        ],
    );
    let parsed = parse(&[sheet], None, &WorkbookMappingRequest::default());
    assert_eq!(parsed.rows.len(), 2);
    assert_eq!(parsed.rows[0].row_status, ImportRowStatus::Candidate);
    assert_eq!(parsed.rows[1].row_status, ImportRowStatus::Preserved);
    assert_eq!(parsed.rows[0].raw_row["근무지(주소)"], json!("서울"));
    assert_eq!(parsed.rows[1].raw_row.get("계좌번호"), None);
    assert_eq!(
        parsed.rows[0].raw_row,
        json!({ "성명": "홍길동", "근무지(주소)": "서울", "국적": "대한민국" }),
        "nothing but the mapped columns: nationality has a field"
    );
    let nationality = &parsed.rows[0].canonical.as_ref().unwrap().facts["nationality"];
    assert!(
        parsed.rows[0]
            .raw_row
            .as_object()
            .unwrap()
            .values()
            .any(|v| v == nationality)
    );
    assert_eq!(
        parsed.rows[0].source_metadata["dropped_restricted_columns"],
        json!(["계좌번호", "퇴직금중간정산일", "메모", "기본급"])
    );
    for header in ["메모", "기본급"] {
        let column = parsed.columns.iter().find(|c| c.source_header == header);
        let column = column.unwrap_or_else(|| panic!("{header} is still listed"));
        assert_eq!(
            (column.classification.as_str(), column.preview_allowed),
            ("restricted", false),
            "{header}"
        );
    }
    let preview = masked_preview_values(&parsed.rows[0].raw_row, &parsed.columns);
    assert_eq!(preview["근무지(주소)"], json!("••••"));
    assert_eq!(preview.get("계좌번호"), None);
    assert_eq!(preview.get("메모"), None);
}

/// A home address, a personal email and a note have no import field: their cells are
/// dropped at the boundary and never reach the stored row or its canonical facts.
#[test]
fn address_email_and_note_cells_never_reach_the_stored_row() {
    let sheet = grid(
        "Roster",
        &[
            (0, 0, t("name")),
            (0, 1, t("address")),
            (0, 2, t("personal_email")),
            (0, 3, t("register_note")),
            (1, 0, t("Avery Stone")),
            (1, 1, t("Seoul Gangnam-gu Teheran-ro 1")),
            (1, 2, t("avery@example.com")),
            (1, 3, t("Prefers night shifts")),
        ],
    );
    let parsed = parse(&[sheet], None, &WorkbookMappingRequest::default());
    let row = &parsed.rows[0];
    let stored = format!(
        "{} {}",
        row.raw_row,
        serde_json::to_value(&row.canonical).unwrap()
    );
    for cell in ["Teheran", "avery@example.com", "night shifts"] {
        assert!(!stored.contains(cell), "{cell} in {stored}");
    }
    let preview = masked_preview_values(&row.raw_row, &parsed.columns);
    assert!(!serde_json::to_string(&preview).unwrap().contains("Teheran"));
}

/// An emergency contact in three columns is staged as one contact, never stored with the
/// row; one cell (name/relation/phone) reads the same.
#[test]
fn an_emergency_contact_in_three_columns_is_staged_as_one_contact() {
    let three = grid(
        "Roster",
        &[
            (0, 0, t("name")),
            (0, 1, t("emergency_contact_name")),
            (0, 2, t("emergency_contact_relation")),
            (0, 3, t("emergency_contact_phone")),
            (1, 0, t("Avery Stone")),
            (1, 1, t("Hana Lee")),
            (1, 2, t("SPOUSE")),
            (1, 3, t("010-1234-5678")),
        ],
    );
    let one = grid(
        "Roster",
        &[
            (0, 0, t("name")),
            (0, 1, t("emergency_contacts")),
            (1, 0, t("Avery Stone")),
            (1, 1, t("Hana Lee/SPOUSE/010-1234-5678")),
        ],
    );
    let want = serde_json::json!([{"name": "Hana Lee", "relation": "SPOUSE", "phone": "+821012345678", "contact_notified": false}]);
    for sheet in [three, one] {
        let parsed = parse(&[sheet], None, &WorkbookMappingRequest::default());
        let row = &parsed.rows[0];
        let stored = format!(
            "{} {}",
            row.raw_row,
            serde_json::to_value(&row.canonical).unwrap()
        );
        for cell in ["Hana Lee", "1234-5678", "SPOUSE"] {
            assert!(!stored.contains(cell), "{cell} in {stored}");
        }
        let staged: Vec<_> = (parsed.staged_facts.iter())
            .map(|(_, field, value)| {
                (
                    field.as_str(),
                    serde_json::from_str::<serde_json::Value>(value).unwrap(),
                )
            })
            .collect();
        assert_eq!(staged, [("emergency_contacts", want.clone())]);
    }
}

/// A person's row whose name cell is empty was left out without a word. A row that holds only
/// what no column takes (a running number) and a totals row stay unsaid.
#[test]
fn a_row_without_a_name_is_said_with_its_cell() {
    let sheet = grid(
        "Roster",
        &[
            (0, 0, t("employee_number")),
            (0, 1, t("name")),
            (0, 2, t("hire_date")),
            (0, 3, t("Running no.")),
            (1, 0, t("E-1")),
            (1, 1, t("Named One")),
            (2, 0, t("E-2")),
            (2, 2, t("2024-03-04")),
            (3, 3, t("3")),
            (4, 0, t("Total")),
        ],
    );
    let parsed = parse(&[sheet], None, &WorkbookMappingRequest::default());
    let notes: Vec<_> = (parsed.notes.iter())
        .map(|n| (n.reason, n.blocking, n.row, n.cell.as_deref()))
        .collect();
    assert_eq!(
        notes,
        [
            ("name_missing", false, Some(3), Some("B3")),
            ("summary_row_skipped", false, Some(5), None),
        ]
    );
}
