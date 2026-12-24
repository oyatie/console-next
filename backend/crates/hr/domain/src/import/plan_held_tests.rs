// SPDX-License-Identifier: LicenseRef-Proprietary
//! No value a row gives is dropped without a word: what an import does not write is held, with
//! where it is done instead. Names and values are made up.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::plan::{Decisions, ImportRow, LeaveOnFile, PlannedRow};

fn planned(world: &World, r: ImportRow) -> PlannedRow {
    world.plan(&[r], &Decisions::default()).remove(0)
}

/// `(field, from, to, route)` of what a row holds back.
fn held(plan: &PlannedRow) -> Vec<(&str, Option<&str>, &str, &str)> {
    (plan.deferred.iter())
        .map(|d| {
            let to = d.to.as_deref().unwrap_or_default();
            (d.field, d.from.as_deref(), to, d.route)
        })
        .collect()
}

/// A person at Plant 1 of Acme; Acme also has Plant 2.
fn placed() -> World {
    let (here, there) = (Uuid::new_v4(), Uuid::new_v4());
    let mut on_file = person("E-1", "Kim One", "ACTIVE");
    on_file.workplace_id = Some(here);
    on_file.employment_type = Some("CONTRACT".into());
    on_file.contract_end_date = Some("2026-03-03".into());
    on_file.probation_end_date = Some("2024-05-03".into());
    let mut world = World::new(vec![on_file]);
    (world.workplaces).extend([
        ("Plant 1".into(), vec![here]),
        ("Plant 2".into(), vec![there]),
    ]);
    (world.company_workplaces).insert("Acme".into(), vec![here, there]);
    world
}

fn same() -> ImportRow {
    row("f|r2", Some("E-1"), "Kim One")
}

#[test]
fn another_workplace_is_held_and_the_same_one_is_no_change() {
    let world = placed();
    let mut moved = same();
    moved.workplace = Some("Plant 2".into());
    let change = (
        "workplace",
        Some("Plant 1"),
        "Plant 2",
        "lifecycle_transfer",
    );
    assert_eq!(held(&planned(&world, moved.clone())), [change]);
    moved.workplace = Some("Plant 1".into());
    assert_eq!(held(&planned(&world, moved)), []);
}

#[test]
fn a_person_with_no_workplace_is_told_where_the_file_places_them() {
    let mut world = placed();
    world.people[0].workplace_id = None;
    world.people[0].company = crate::import::plan::ENTITY_UNDECIDED.into();
    world.people[0].org_unit = None;
    let mut filled = same();
    filled.company = "Acme".into();
    filled.workplace = Some("Plant 2".into());
    filled.org_unit = Some("Sales".into());
    assert_eq!(
        held(&planned(&world, filled)),
        [
            ("company", None, "Acme", "placement"),
            ("org_unit", None, "Sales", "placement"),
            ("workplace", None, "Plant 2", "placement"),
        ]
    );
}

#[test]
fn contract_and_probation_ends_that_differ_are_held() {
    let mut world = placed();
    let mut changed = same();
    changed.contract_end_date = Some("2027.03.03".into());
    changed.probation_end_date = Some("2024-06-03".into());
    for setup in [false, true] {
        world.setup = setup;
        assert_eq!(
            held(&planned(&world, changed.clone())),
            [
                (
                    "contract_end_date",
                    Some("2026-03-03"),
                    "2027-03-03",
                    "lifecycle"
                ),
                (
                    "probation_end_date",
                    Some("2024-05-03"),
                    "2024-06-03",
                    "correction"
                ),
            ]
        );
    }
    changed.contract_end_date = Some("2026-03-03".into());
    changed.probation_end_date = Some("2024-05-03".into());
    assert_eq!(held(&planned(&world, changed.clone())), []);
    changed.contract_end_date = Some("soon".into());
    assert_eq!(
        planned(&world, changed).refusal_field,
        Some("contract_end_date")
    );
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

/// Nothing is done to the record of someone who left but a correction of the day they left.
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
/// leave, the two end dates with an employment type.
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
            ("contract_end_date", None, "2027-03-03", "correction"),
            ("probation_end_date", None, "2024-06-03", "correction"),
            ("leave_start_date", None, "2026-09-01", "leave"),
            ("leave_type", None, "CHILDCARE", "leave"),
            ("leave_return_date", None, "someday", "leave"),
        ]
    );
    new.employment_type = Some("CONTRACT".into());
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
