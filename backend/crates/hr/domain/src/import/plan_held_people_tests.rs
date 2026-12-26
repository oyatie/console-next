// SPDX-License-Identifier: LicenseRef-Proprietary
//! What is held for people on file by what they are: on leave, former, or without a number.

use super::*;

/// The two dates need no employment type: the first ones are written, another one is held as ever.
#[test]
fn end_dates_beside_no_employment_type_are_recorded_all_the_same() {
    let mut world = placed();
    let person = &mut world.people[0];
    person.employment_type = None;
    (person.contract_end_date, person.probation_end_date) = (None, None);
    let mut dated = same();
    dated.contract_end_date = Some("2027-03-03".into());
    dated.probation_end_date = Some("2024-06-03".into());
    let plan = planned(&world, dated.clone());
    assert_eq!((plan.facts.len(), plan.deferred.len()), (2, 0));
    world.people[0].contract_end_date = Some("2026-03-03".into());
    let plan = planned(&world, dated.clone());
    let held: Vec<_> = plan.deferred.iter().map(|d| (d.field, d.route)).collect();
    assert_eq!(held, [("contract_end_date", "lifecycle")]);
    // Before go-live another one is written too.
    world.setup = true;
    let plan = planned(&world, dated);
    assert_eq!((plan.facts.len(), plan.deferred.len()), (2, 0));
    assert_eq!(plan.facts[0].from.as_deref(), Some("2026-03-03"));
}

#[test]
fn leave_cells_that_differ_are_held() {
    let mut world = placed();
    let mut changed = same();
    changed.leave_start_date = Some("2026-05-01".into());
    changed.leave_type = Some("CHILDCARE".into());
    changed.leave_return_date = Some("2027-01-31".into());
    assert_eq!(
        held(&planned(&world, changed.clone())),
        [
            ("leave_start_date", None, "2026-05-01", "leave"),
            ("leave_type", None, "CHILDCARE", "leave"),
            ("leave_return_date", None, "2027-01-31", "leave"),
        ]
    );
    world.people[0].status = "ON_LEAVE".into();
    world.people[0].leave = Some(LeaveOnFile {
        start_date: "2026-05-01".into(),
        leave_type: Some("CHILDCARE".into()),
        expected_return_date: Some("2026-11-01".into()),
    });
    let change = (
        "leave_return_date",
        Some("2026-11-01"),
        "2027-01-31",
        "leave",
    );
    assert_eq!(held(&planned(&world, changed)), [change]);
}

/// Of what a row changes for someone who left, only the last day is corrected on their record.
#[test]
fn what_a_former_employees_row_changes_is_named() {
    let mut world = placed();
    world.people[0].status = "EXITED".into();
    world.people[0].exit_date = Some(time::macros::date!(2025 - 12 - 31));
    let mut changed = same();
    changed.exit_date = Some("2025-11-30".into());
    changed.workplace = Some("Plant 2".into());
    changed.contract_end_date = Some("2025-11-30".into());
    changed.leave_start_date = Some("2025-05-01".into());
    assert_eq!(
        held(&planned(&world, changed.clone())),
        [
            ("workplace", Some("Plant 1"), "Plant 2", "former"),
            ("exit_date", Some("2025-12-31"), "2025-11-30", "correction"),
            (
                "contract_end_date",
                Some("2026-03-03"),
                "2025-11-30",
                "former"
            ),
            ("leave_start_date", None, "2025-05-01", "former"),
        ]
    );
    let mut equal = same();
    equal.exit_date = Some("2025.12.31".into());
    assert_eq!(held(&planned(&world, equal)), []);
}

#[test]
fn a_registration_number_nobody_recorded_is_named_as_written() {
    let mut world = placed();
    let mut numbered = same();
    numbered.has_rrn = true;
    let first = planned(&world, numbered.clone());
    assert_eq!(
        (first.outcome, first.staged_facts.as_slice()),
        ("update", &["rrn".to_owned()][..])
    );
    world.people[0].rrn_hmac_v2 = numbered.rrn_hmac_v2.clone();
    let again = planned(&world, numbered);
    assert_eq!((again.outcome, again.staged_facts.len()), ("unchanged", 0));
}

/// A new person's cells that need another cell: the leave columns count with the status on
/// leave. The two end dates need none: without an employment type they are kept all the same.
#[test]
fn a_new_persons_cells_that_need_another_one_are_held() {
    let mut new = row("f|r2", Some("E-2"), "Lee Two");
    new.contract_end_date = Some("2027-03-03".into());
    new.probation_end_date = Some("2024-06-03".into());
    new.leave_start_date = Some("2026-09-01".into());
    new.leave_type = Some("CHILDCARE".into());
    new.leave_return_date = Some("someday".into());
    let world = placed();
    let alone = planned(&world, new.clone());
    assert_eq!(alone.outcome, "insert");
    assert_eq!(
        held(&alone),
        [
            ("leave_start_date", None, "2026-09-01", "leave"),
            ("leave_type", None, "CHILDCARE", "leave"),
            ("leave_return_date", None, "someday", "leave"),
        ]
    );
    let kept = alone.new_person.unwrap();
    assert_eq!(
        (kept.contract_end_date, kept.probation_end_date),
        (Some("2027-03-03".into()), Some("2024-06-03".into()))
    );
    new.status = Some("ON_LEAVE".into());
    new.leave_return_date = Some("2027-08-31".into());
    assert_eq!(held(&planned(&world, new.clone())), []);
    // Leave taken before someone left has no place in the record.
    new.status = None;
    new.leave_type = None;
    new.leave_return_date = None;
    new.exit_date = Some("2026-09-30".into());
    let former = planned(&world, new);
    assert_eq!(
        held(&former),
        [("leave_start_date", None, "2026-09-01", "former")]
    );
}

#[test]
fn another_identity_type_is_held_until_the_first_number_brings_it() {
    let mut world = placed();
    world.people[0].id_type = Some("RRN".into());
    let mut typed = same();
    typed.id_type = Some("DOMESTIC_RESIDENCE".into());
    let change = ("id_type", Some("RRN"), "DOMESTIC_RESIDENCE", "correction");
    assert_eq!(held(&planned(&world, typed.clone())), [change]);
    typed.id_type = Some("RRN".into());
    assert_eq!(held(&planned(&world, typed)), []);
}
