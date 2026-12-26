// SPDX-License-Identifier: LicenseRef-Proprietary
//! Review items that only tell: a phone, a kept fact, one that did not read, a repeated note.

use super::*;

#[test]
fn only_a_phone_kept_off_the_record_is_sent_back_for_that_person_in_words() {
    let mut untyped = plan("new", "insert", None, None);
    untyped.new_person = Some(new_person(Some("E-1")));
    let mut typed = plan("typed", "insert", None, None);
    typed.new_person = Some(NewPerson {
        employment_type: Some("REGULAR".into()),
        ..new_person(Some("E-2"))
    });
    let mut on_file = plan("on_file", "update", None, None);
    on_file.staged_facts = vec!["phone".into()];
    let mut own = plan("own", "unchanged", None, None);
    own.staged_kept = vec!["phone".into()];
    let rows: Vec<ImportRow> = ["new", "typed", "on_file", "own"]
        .iter()
        .map(|key| ImportRow {
            source_key: (*key).into(),
            has_phone: true,
            ..ImportRow::default()
        })
        .collect();
    let queue = review_queue(
        &rows,
        &[untyped, typed, on_file, own],
        &[],
        &|key, field| Some(format!("{key}:{field}")),
    );
    let sent: Vec<_> = queue
        .items
        .iter()
        .filter(|i| i.reason == "phone_unstored")
        .map(|i| {
            (
                i.id.as_str(),
                i.blocking,
                i.field,
                i.resolution.as_ref().map(|r| r.decision),
            )
        })
        .collect();
    // A new person's phone is stored with or without an employment type, and one on file
    // takes the sheet's; only the uploader's own stays as it is.
    assert_eq!(
        sent,
        [("own#phone_unstored:phone", false, Some("phone"), None)]
    );
}

#[test]
fn a_note_that_repeats_its_rows_refusal_is_one_item() {
    let refused = plan("k", "refused", Some("rrn_invalid"), Some("rrn"));
    let rows = [ImportRow {
        source_key: "k".into(),
        ..ImportRow::default()
    }];
    let note = |row: i32| Note {
        reason: "rrn_invalid",
        blocking: false,
        sheet: refused.sheet.clone(),
        row: Some(row),
        cell: Some(format!("B{row}")),
        rows: 1,
    };
    // The same row's note goes; another row's (a known person, matched by number) stays.
    let notes = [note(refused.row), note(refused.row + 1)];
    let queue = review_queue(&rows, std::slice::from_ref(&refused), &notes, &|_, _| None);
    let items: Vec<_> = (queue.items.iter())
        .map(|i| (i.reason, i.blocking, i.row))
        .collect();
    assert_eq!(
        items,
        [
            ("rrn_invalid", true, Some(3)),
            ("rrn_invalid", false, Some(4))
        ]
    );
}

/// A home address or personal email the record already holds, and the uploader cannot read,
/// is kept and named per person: never blocking, never a value.
#[test]
fn a_kept_staged_fact_is_named_and_never_blocks() {
    let mut on_file = plan("on_file", "unchanged", None, None);
    on_file.staged_kept = vec!["address".into(), "personal_email".into()];
    let rows = [ImportRow {
        source_key: "on_file".into(),
        ..ImportRow::default()
    }];
    let queue = review_queue(&rows, &[on_file], &[], &|key, field| {
        Some(format!("{key}:{field}"))
    });
    let kept: Vec<_> = (queue.items.iter())
        .filter(|i| i.reason == "staged_fact_kept")
        .map(|i| (i.id.as_str(), i.blocking, i.field, i.value.clone()))
        .collect();
    assert_eq!(
        kept,
        [
            (
                "on_file#staged_fact_kept:address",
                false,
                Some("address"),
                None
            ),
            (
                "on_file#staged_fact_kept:personal_email",
                false,
                Some("personal_email"),
                None
            ),
        ]
    );
}

/// A roster fact that did not read stays empty on the person, and the review list says so.
#[test]
fn a_fact_that_did_not_read_is_listed_for_its_row() {
    let mut new = plan("new", "insert", None, None);
    new.new_person = Some(new_person(Some("E-1")));
    new.facts_unread = vec!["nationality".into()];
    let mut refused = plan(
        "refused",
        "refused",
        Some("identity_mismatch"),
        Some("name"),
    );
    refused.facts_unread = vec!["nationality".into()];
    let rows = ["new", "refused"].map(|key| ImportRow {
        source_key: key.into(),
        ..ImportRow::default()
    });
    let queue = review_queue(&rows, &[new, refused], &[], &|_, _| Some("J2".into()));
    let listed: Vec<_> = (queue.items.iter())
        .filter(|item| item.reason == "fact_invalid")
        .map(|item| {
            (
                item.id.as_str(),
                item.blocking,
                item.field,
                item.cell.as_deref(),
            )
        })
        .collect();
    let of_new = (
        "new#fact_invalid:nationality",
        false,
        Some("nationality"),
        Some("J2"),
    );
    assert_eq!(listed, [of_new]);
}
