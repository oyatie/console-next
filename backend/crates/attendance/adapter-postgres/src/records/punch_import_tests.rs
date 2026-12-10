// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::{MAX_EVIDENCE_NOTE_CHARS, build_import_evidence_note};
use crate::schedule::{ScheduleStoreError, codes};

#[test]
fn build_import_evidence_note_enforces_db_char_limit() {
    let ok = build_import_evidence_note("punches.csv", Some("  october batch  ")).unwrap();
    assert_eq!(ok, "punches.csv — october batch");

    let bare = build_import_evidence_note("punches.csv", Some("   ")).unwrap();
    assert_eq!(bare, "punches.csv");

    let exact_note = "a".repeat(MAX_EVIDENCE_NOTE_CHARS - "p.csv — ".chars().count());
    let at_limit = build_import_evidence_note("p.csv", Some(&exact_note)).unwrap();
    assert_eq!(at_limit.chars().count(), MAX_EVIDENCE_NOTE_CHARS);

    let multibyte = char::from_u32(0xAC00).unwrap().to_string();
    let too_long_note = multibyte.repeat(MAX_EVIDENCE_NOTE_CHARS + 1);
    assert!(matches!(
        build_import_evidence_note("p.csv", Some(&too_long_note)),
        Err(ScheduleStoreError::Invalid(codes::REASON_INVALID))
    ));

    // Filename + separator + note exceeding 500 chars must be rejected before hitting Postgres.
    let long_filename = "f".repeat(120);
    let combined_overflow = "n".repeat(400);
    assert!(matches!(
        build_import_evidence_note(&long_filename, Some(&combined_overflow)),
        Err(ScheduleStoreError::Invalid(codes::REASON_INVALID))
    ));
}
