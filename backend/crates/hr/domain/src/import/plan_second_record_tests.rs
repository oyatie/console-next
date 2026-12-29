// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sheet never makes a second record of somebody on file without asking: its employee number is one nobody
//! has, so their name, birth date and registration number say who the row may be. Names and values are made up.

use time::Date;
use time::macros::date;
use uuid::Uuid;

use super::{World, person, row};
use crate::import::plan::{Decisions, Exclusion, IdentityPick, ImportRow, OnFile, PlannedRow};

const BORN: Date = date!(1962 - 03 - 04);

fn on_file(number: &str, birth_date: Option<Date>, rrn: Option<&[u8]>) -> OnFile {
    OnFile {
        birth_date,
        rrn_hmac_v2: rrn.map(Into::into),
        ..person(number, "Kim One", "ACTIVE")
    }
}

/// The row of `Kim One` with a new employee number and the registration number `rrn:f|r2`, which says when they
/// were born; no column for the birth date.
fn numbered() -> ImportRow {
    ImportRow {
        number_birth_date: Some(BORN),
        ..row("f|r2", Some("E-99"), "Kim One")
    }
}

fn plan(world: &World, row: &ImportRow, pick: Option<Option<Uuid>>) -> PlannedRow {
    let mut answers = Decisions::default();
    if let Some(employee_id) = pick {
        let pick = IdentityPick { employee_id };
        answers.identity.insert(row.source_key.clone(), pick);
    }
    world.plan(std::slice::from_ref(row), &answers).remove(0)
}

fn asked(plan: &PlannedRow) -> Vec<(Uuid, &str)> {
    assert_eq!(plan.outcome, "unresolved_identity");
    (plan.candidates.iter())
        .map(|c| (c.employee_id, c.basis))
        .collect()
}

#[test]
fn a_number_in_the_sheet_and_none_on_file_asks_by_the_birth_date_it_says() {
    let world = World::new(vec![on_file("E-1", Some(BORN), None)]);
    let known = world.people[0].id;
    let row = numbered();
    assert_eq!(
        asked(&plan(&world, &row, None)),
        [(known, "name_birth_date")]
    );
    // Both answers finish the row.
    let same = plan(&world, &row, Some(Some(known)));
    assert_eq!(
        (same.employee_id, same.matched_by),
        (Some(known), Some("pick"))
    );
    let other = plan(&world, &row, Some(None));
    let number = other.employee_number.as_deref();
    assert_eq!((other.outcome, number), ("insert", Some("E-99")));
    // Another day on file asks too, by the name alone: a record can hold a lunar birthday.
    let lunar = World::new(vec![on_file("E-1", Some(date!(1962 - 01 - 28)), None)]);
    let known = lunar.people[0].id;
    assert_eq!(asked(&plan(&lunar, &row, None)), [(known, "name_only")]);
}

#[test]
fn a_number_on_both_sides_decides_without_a_question() {
    let same = World::new(vec![on_file("E-1", Some(BORN), Some(b"rrn:f|r2"))]);
    let found = plan(&same, &numbered(), None);
    let person = Some(same.people[0].id);
    assert_eq!((found.employee_id, found.matched_by), (person, Some("rrn")));
    let other = World::new(vec![on_file("E-1", Some(BORN), Some(b"rrn:other"))]);
    assert_eq!(plan(&other, &numbered(), None).outcome, "insert");
}

#[test]
fn a_birth_date_in_the_sheet_only_asks_by_the_name() {
    let mut dated = numbered();
    dated.birth_date = Some("1962-03-04".into());
    let world = World::new(vec![on_file("E-1", None, None)]);
    let known = world.people[0].id;
    for row in [dated.clone(), numbered()] {
        assert_eq!(asked(&plan(&world, &row, None)), [(known, "name_only")]);
    }
    // Where both have a birth date and they differ, it is somebody else.
    let other = World::new(vec![on_file("E-1", Some(date!(1963 - 03 - 04)), None)]);
    assert_eq!(plan(&other, &dated, None).outcome, "insert");
}

#[test]
fn two_people_with_one_name_and_birth_date_are_both_offered() {
    let world = World::new(vec![
        on_file("E-1", Some(BORN), None),
        on_file("E-2", Some(BORN), None),
    ]);
    let both = [
        (world.people[0].id, "name_birth_date"),
        (world.people[1].id, "name_birth_date"),
    ];
    assert_eq!(asked(&plan(&world, &numbered(), None)), both);
    let second = plan(&world, &numbered(), Some(Some(both[1].0)));
    assert_eq!(second.employee_id, Some(both[1].0));
    // One whose own registration number is another is not offered.
    let one_known = World::new(vec![
        on_file("E-1", Some(BORN), Some(b"rrn:other")),
        on_file("E-2", Some(BORN), None),
    ]);
    let left = one_known.people[1].id;
    let row = numbered();
    assert_eq!(
        asked(&plan(&one_known, &row, None)),
        [(left, "name_birth_date")]
    );
}

#[test]
fn whom_another_row_names_by_a_number_is_not_asked_about() {
    let world = World::new(vec![on_file("E-1", None, None)]);
    let known = world.people[0].id;
    let rows = [
        row("f|r1", Some("E-1"), "Kim One"),
        numbered(),
        row("f|r3", None, "Kim One"),
    ];
    let planned = world.plan(&rows, &Decisions::default());
    assert_eq!(planned[0].employee_id, Some(known));
    let number = planned[1].employee_number.as_deref();
    assert_eq!((planned[1].outcome, number), ("insert", Some("E-99")));
    // A row without a number may be the same line once more.
    assert_eq!(asked(&planned[2]), [(known, "name_only")]);

    // Left out, the first row names nobody: they may have been given the new number.
    let mut without = Decisions::default();
    let left_out = Exclusion {
        reason_code: "DUPLICATE".into(),
        note: None,
    };
    without.exclusions.insert("f|r1".into(), left_out);
    let planned = world.plan(&rows, &without);
    assert_eq!(asked(&planned[1]), [(known, "name_only")]);

    // The same birth date as well is no accident: asked, whoever else is in the file.
    let twice = World::new(vec![on_file("E-1", Some(BORN), None)]);
    let planned = twice.plan(&rows, &Decisions::default());
    let known = twice.people[0].id;
    assert_eq!(asked(&planned[1]), [(known, "name_birth_date")]);
}
