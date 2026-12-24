//! The queue over hand-made plan rows (values are made up).
#![allow(clippy::unwrap_used)]

use uuid::Uuid;

use super::*;
use crate::import::plan::{Candidate, Deferred, NewPerson};

fn plan(
    key: &str,
    outcome: &'static str,
    code: Option<&'static str>,
    field: Option<&'static str>,
) -> PlannedRow {
    PlannedRow {
        source_key: key.into(),
        sheet: "명부".into(),
        row: 3,
        name: "가".into(),
        outcome,
        employee_id: None,
        employee_number: None,
        observed: None,
        diff: Vec::new(),
        deferred: Vec::new(),
        new_person: None,
        first_place: None,
        refusal_code: code,
        refusal_field: field,
        unit_name: None,
        workplace_name: None,
        candidates: Vec::new(),
        exclusion_code: None,
        matched_by: None,
        facts: Vec::new(),
        facts_unread: Vec::new(),
        staged_facts: Vec::new(),
        staged_kept: Vec::new(),
    }
}

fn new_person(number: Option<&str>) -> NewPerson {
    NewPerson {
        employee_number: number.map(Into::into),
        status: "ACTIVE",
        hire_date: Some("2024-01-01".into()),
        exit_date: None,
        birth_date: None,
        org_unit: None,
        org_unit_id: None,
        migrated_former: false,
        workplace_id: None,
        employment_type: None,
        unresolved_org_unit: None,
        org_unit_path: Vec::new(),
        employee_number_source: None,
        leave: None,
        unplaced_reason: None,
        sex: None,
        contract_end_date: None,
        probation_end_date: None,
        id_type: None,
        data_health_flags: Vec::new(),
    }
}

#[test]
fn every_item_names_its_reason_cell_and_resolution_and_values_are_grouped() {
    let candidate = Uuid::new_v4();
    let mut waiting = plan("a", "unresolved_identity", None, None);
    waiting.candidates.push(Candidate {
        employee_id: candidate,
        employee_number: Some("E-1".into()),
        status: "ACTIVE".into(),
        basis: "name_only",
        company: "Co".into(),
        org_unit: None,
        birth_date_masked: None,
    });
    let bad_date = plan("b", "refused", Some("invalid_date"), Some("hire_date"));
    let status = plan(
        "c",
        "refused",
        Some("status_unmapped"),
        Some("employment_status"),
    );
    let status_again = plan(
        "d",
        "refused",
        Some("status_unmapped"),
        Some("employment_status"),
    );
    let mut unplaced = plan("e", "insert", None, None);
    unplaced.unit_name = Some("총무팀".into());
    unplaced.new_person = Some(new_person(None));
    unplaced.deferred.push(Deferred {
        field: "employment_type",
        from: None,
        to: Some("촉탁".into()),
        route: "value_map",
    });
    let plans = [waiting, bad_date, status, status_again, unplaced];
    let rows: Vec<ImportRow> = plans
        .iter()
        .map(|p| ImportRow {
            source_key: p.source_key.clone(),
            status: Some("파견".into()),
            ..ImportRow::default()
        })
        .collect();
    let notes = [Note {
        reason: "sheet_needs_mapping",
        blocking: true,
        sheet: "업무일지".into(),
        row: None,
        cell: None,
        rows: 1,
    }];
    let cell = |key: &str, field: &str| Some(format!("{key}:{field}"));
    let queue = review_queue(&rows, &plans, &notes, &cell);
    let reasons: Vec<_> = queue
        .items
        .iter()
        .map(|i| (i.reason, i.blocking, i.rows))
        .collect();
    assert_eq!(
        reasons,
        [
            ("sheet_needs_mapping", true, 1),
            ("unresolved_identity", true, 1),
            ("invalid_date", true, 1),
            ("status_unmapped", true, 2),
            ("employment_type_unmapped", true, 1),
            ("unit_unmapped", false, 1),
            ("employee_number_missing", false, 1),
        ]
    );
    assert_eq!((queue.count, queue.blocking), (7, 5));
    // W02: the likely code first, then every code; `null` is the empty answer.
    let kind = queue.items[4].resolution.as_ref().unwrap();
    assert_eq!(
        (kind.decision, kind.choices[0].as_str()),
        ("employment_type_map", "CONTRACT")
    );
    assert_eq!(kind.choices.len(), 9);
    let identity = queue.items[1].resolution.as_ref().unwrap();
    assert_eq!(identity.decision, "identity");
    assert_eq!(identity.choices, [candidate.to_string(), "new".into()]);
    assert_eq!(queue.items[2].cell.as_deref(), Some("b:hire_date"));
    let status = &queue.items[3];
    assert_eq!(status.value.as_deref(), Some("파견"));
    assert_eq!(status.resolution.as_ref().unwrap().decision, "status_map");
    let ids: std::collections::BTreeSet<_> = queue.items.iter().map(|i| &i.id).collect();
    assert_eq!(ids.len(), queue.count, "ids are unique");
}

#[test]
fn a_mismatch_is_excluded_or_corrected_on_the_card_never_picked() {
    // Picking the person a mismatch names plans the same mismatch again: the row is excluded
    // (or the card corrected and the file run again). A conflict is settled by a pick.
    let plans = [
        plan("a", "refused", Some("identity_mismatch"), Some("name")),
        plan("b", "refused", Some("identity_conflict"), Some("rrn")),
    ];
    let rows: Vec<ImportRow> = plans
        .iter()
        .map(|p| ImportRow {
            source_key: p.source_key.clone(),
            ..ImportRow::default()
        })
        .collect();
    let queue = review_queue(&rows, &plans, &[], &|_, _| None);
    let decisions: Vec<_> = queue
        .items
        .iter()
        .map(|i| (i.reason, i.resolution.as_ref().unwrap().decision))
        .collect();
    assert_eq!(
        decisions,
        [
            ("identity_mismatch", "exclusions"),
            ("identity_conflict", "identity")
        ]
    );
}

#[test]
fn missing_hire_date_produces_non_blocking_review_finding() {
    let mut row = plan("u", "insert", None, None);
    let mut person = new_person(Some("E-99"));
    person.hire_date = None;
    person.data_health_flags.push("missing_hire_date");
    row.new_person = Some(person);
    let rows = [ImportRow {
        source_key: "u".into(),
        ..ImportRow::default()
    }];
    let queue = review_queue(&rows, &[row], &[], &|k, f| Some(format!("{k}:{f}")));
    assert_eq!(queue.blocking, 0);
    assert_eq!(queue.count, 1);
    assert_eq!(queue.items[0].reason, "missing_hire_date");
    assert!(!queue.items[0].blocking);
    assert_eq!(queue.items[0].field, Some("hire_date"));
    assert_eq!(queue.items[0].expected_format, Some("YYYY-MM-DD"));
}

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
