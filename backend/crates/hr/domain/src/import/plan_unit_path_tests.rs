// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department cell may state where the department sits, outermost first
//! (`Sales Division > Sales 1`): the plan binds the department at the end of the
//! path and carries the path for the setup that creates missing departments.

use super::{World, person, row};
use crate::import::plan::{Decisions, ImportRow};

fn at(key: &str, number: &str, text: &str) -> ImportRow {
    ImportRow {
        org_unit: Some(text.into()),
        ..row(key, Some(number), "Avery Stone")
    }
}

#[test]
fn a_department_path_binds_the_department_at_its_end_and_the_plan_carries_the_path() {
    let mut on_file = person("E-9", "Robin Lee", "ACTIVE");
    on_file.org_unit = Some("Sales 1".into());
    let mut world = World::new(vec![on_file]);
    let team = uuid::Uuid::new_v4();
    world.units.insert("Sales 1".into(), vec![team]);
    let rows = [
        at("a", "a", "Sales Division > Sales 1"),
        at("b", "b", "Sales Division › New Team"),
        at("c", "c", "Sales 1"),
        at("d", "E-9", "Sales Division > Sales 1"),
    ];
    let plan = world.plan(&rows, &Decisions::default());
    let person = |i: usize| plan[i].new_person.as_ref().unwrap();
    // A path ending in a department the console has binds it, named as the console names it.
    assert_eq!(
        (person(0).org_unit_id, person(0).org_unit.as_deref()),
        (Some(team), Some("Sales 1"))
    );
    assert_eq!(person(0).org_unit_path, ["Sales Division", "Sales 1"]);
    // One the console lacks stays the department question, its whole text kept.
    assert_eq!(person(1).org_unit_id, None);
    let unresolved = person(1).unresolved_org_unit.as_deref();
    assert_eq!(unresolved, Some("Sales Division › New Team"));
    assert_eq!(plan[1].unit_name.as_deref(), unresolved);
    assert_eq!(person(1).org_unit_path, ["Sales Division", "New Team"]);
    // A plain name is a path of one.
    assert_eq!(person(2).org_unit_id, Some(team));
    assert_eq!(person(2).org_unit_path, ["Sales 1"]);
    // A person on file already in that department has no department change.
    assert!(
        plan[3].deferred.iter().all(|d| d.field != "org_unit"),
        "{:?}",
        plan[3].deferred
    );
}

#[test]
fn a_department_whose_own_name_holds_the_separator_is_bound_by_that_name() {
    let mut world = World::new(Vec::new());
    let lab = uuid::Uuid::new_v4();
    let tail = uuid::Uuid::new_v4();
    world.units.insert("R&D > Lab".into(), vec![lab]);
    world.units.insert("Lab".into(), vec![tail]);
    let plan = world.plan(&[at("a", "a", "R&D > Lab")], &Decisions::default());
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.org_unit_id, person.org_unit.as_deref()),
        (Some(lab), Some("R&D > Lab"))
    );
    assert_eq!(person.org_unit_path, ["R&D > Lab"]);
}

#[test]
fn a_former_employee_keeps_the_department_at_the_end_of_the_path() {
    let row = ImportRow {
        status: Some("EXITED".into()),
        exit_date: Some("2025-01-31".into()),
        ..at("a", "a", "Sales Division > Sales 9")
    };
    let plan = World::new(Vec::new()).plan(&[row], &Decisions::default());
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!(person.org_unit.as_deref(), Some("Sales 9"));
    assert_eq!(person.org_unit_path, ["Sales Division", "Sales 9"]);
}
