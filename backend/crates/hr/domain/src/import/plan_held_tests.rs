// SPDX-License-Identifier: LicenseRef-Proprietary
//! No value a row gives is dropped without a word: what an import does not write is held, with
//! where it is done instead. Names and values are made up.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::company_review::company_key;
use crate::import::facts::STAGED_FACTS;
use crate::import::form::{Again, form_spec};
use crate::import::names::answer_key;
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

/// A workplace cell is read as it is for a new person, so what placed someone the first time is
/// no change the second.
#[test]
fn a_workplace_that_reads_as_the_one_on_file_is_no_change() {
    let mut world = placed();
    let mut again = same();
    for spelled in ["Plant1", "plant-1", "\u{ff30}lant 1"] {
        again.workplace = Some(spelled.into());
        assert_eq!(held(&planned(&world, again.clone())), [], "{spelled}");
    }
    // The operator said which workplace the text means.
    again.workplace = Some("Seaside".into());
    let key = answer_key(&again, "Seaside", false);
    let to = |at: usize| world.company_workplaces["Acme"][at];
    for (at, changes) in [(0, 0), (1, 1)] {
        let mut chosen = Decisions::default();
        (chosen.workplace_map).insert(key.clone(), Some(to(at)));
        let plan = world.plan(std::slice::from_ref(&again), &chosen);
        assert_eq!(held(&plan[0]).len(), changes);
    }
    // A name two workplaces have is still the one on file.
    let twin = Uuid::new_v4();
    world.workplaces.get_mut("Plant 1").unwrap().push(twin);
    again.workplace = Some("Plant1".into());
    assert_eq!(held(&planned(&world, again.clone())), []);
    // A department cell that names the workplace places people directly under it.
    world.workplaces.get_mut("Plant 1").unwrap().pop();
    world.people[0].org_unit = None;
    again.org_unit = Some("Plant 1".into());
    assert_eq!(held(&planned(&world, again)), []);
}

/// What the operator chose in an earlier import tells the person's own place from another one.
#[test]
fn a_place_chosen_in_an_earlier_import_is_no_change() {
    let mut world = placed();
    let (here, unit) = (world.people[0].workplace_id, Some(Uuid::new_v4()));
    world.people[0].org_unit_id = unit;
    let mut again = same();
    again.workplace = Some("Seaside".into());
    again.org_unit = Some("Field force".into());
    let listed = |workplace, unit| {
        let mut row = again.clone();
        (row.chosen_workplace, row.chosen_unit) = (workplace, unit);
        let plan = planned(&world, row);
        plan.deferred.iter().map(|d| d.field).collect::<Vec<_>>()
    };
    assert_eq!(listed(None, None), ["org_unit", "workplace"]);
    assert_eq!(listed(here, None), ["org_unit"]);
    assert_eq!(listed(None, unit), ["workplace"]);
    let other = Some(Uuid::new_v4());
    assert_eq!(listed(other, other), ["org_unit", "workplace"]);
}

#[test]
fn a_status_the_import_does_not_write_is_held() {
    let mut world = placed();
    let mut row = same();
    for (says, route) in [
        ("EXITED", "exit_case"),
        ("ON_LEAVE", "leave"),
        ("PRE_HIRE", "lifecycle"),
    ] {
        row.status = Some(says.into());
        assert_eq!(
            held(&planned(&world, row.clone())),
            [("employment_status", Some("ACTIVE"), says, route)]
        );
    }
    // The date says it too: one line, with the date.
    row.status = Some("EXITED".into());
    row.exit_date = Some("2026-09-30".into());
    assert_eq!(
        held(&planned(&world, row.clone())),
        [("exit_date", None, "2026-09-30", "exit_case")]
    );
    // Someone who left, in a row that says so without the date, is no rehire.
    row.exit_date = None;
    world.people[0].status = "EXITED".into();
    world.people[0].exit_date = Some(time::macros::date!(2025 - 12 - 31));
    assert_eq!(held(&planned(&world, row)), []);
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

/// The guide says, column by column, what a later upload does to a person on file: this is it.
/// An address, email or note is weighed against the record outside the planner.
#[test]
fn every_column_of_a_person_on_file_does_what_the_guide_says() {
    // The row differs from the record in `key` alone; `recorded`: the record holds a value.
    let differs = |key: &str, recorded: bool| {
        let mut world = placed();
        let mut row = same();
        let person = &mut world.people[0];
        (person.facts).insert("nationality".into(), "VNM".into());
        match key {
            "name" => row.name_key = "kimtwo".into(),
            "rrn" => {
                row.has_rrn = true;
                person.rrn_hmac_v2 = recorded.then(|| b"another".to_vec());
            }
            "id_type" => row.id_type = Some("DOMESTIC_RESIDENCE".into()),
            "employee_number" => {
                row.employee_number = Some("E-7".into());
                person.rrn_hmac_v2 = row.rrn_hmac_v2.clone();
            }
            "company" => {
                row.company = "Beta".into();
                (world.company_workplaces).insert(company_key(&row), vec![Uuid::new_v4()]);
            }
            "workplace" => row.workplace = Some("Plant 2".into()),
            "org_unit" => row.org_unit = Some("Sales".into()),
            "hire_date" => row.hire_date = Some("2024-03-05".into()),
            "employment_status" => row.status = Some("ON_LEAVE".into()),
            "employment_type" => {
                row.employment_type = Some("REGULAR".into());
                person.employment_type = recorded.then(|| "CONTRACT".into());
            }
            "job" => {
                row.job = Some("Sales".into());
                person.job = recorded.then(|| "HR".into());
            }
            "position" => row.position = Some("Lead".into()),
            "phone" => row.has_phone = true,
            "exit_date" => row.exit_date = Some("2026-09-30".into()),
            "contract_end_date" => row.contract_end_date = Some("2027-03-03".into()),
            "probation_end_date" => row.probation_end_date = Some("2024-06-03".into()),
            "leave_start_date" => row.leave_start_date = Some("2026-05-01".into()),
            "leave_type" => row.leave_type = Some("CHILDCARE".into()),
            "leave_return_date" => row.leave_return_date = Some("2027-01-31".into()),
            fact => {
                row.facts.insert(fact.into(), "2020-01-01".into());
                if recorded {
                    person.facts.insert(fact.into(), "2019-01-01".into());
                }
            }
        }
        planned(&world, row)
    };
    let written = |plan: &PlannedRow| {
        !plan.diff.is_empty() || !plan.facts.is_empty() || !plan.staged_facts.is_empty()
    };
    for column in &form_spec().columns {
        let key = column.key.as_str();
        if STAGED_FACTS.contains(&key) {
            continue;
        }
        let (over, first) = (differs(key, true), differs(key, false));
        let does = (written(&over), written(&first));
        match column.again {
            Again::Changes => assert_eq!(does, (true, true), "{key}"),
            Again::Once => assert_eq!(does, (false, true), "{key}"),
            Again::Matches => assert_eq!(over.outcome, "refused", "{key}"),
            Again::Stays => {
                assert_eq!((does, over.outcome), ((false, false), "unchanged"), "{key}");
                // Named, a phone among the review's own items.
                assert!(key == "phone" || !over.deferred.is_empty(), "{key}");
            }
        }
    }
}

/// Without an employment type nothing on the console takes the two dates.
#[test]
fn end_dates_beside_no_employment_type_ask_for_it_first() {
    let mut world = placed();
    world.people[0].employment_type = None;
    world.people[0].contract_end_date = None;
    world.people[0].probation_end_date = None;
    let mut dated = same();
    dated.contract_end_date = Some("2027-03-03".into());
    dated.probation_end_date = Some("2024-06-03".into());
    let routes = |row: &ImportRow| -> Vec<_> {
        let plan = planned(&world, row.clone());
        plan.deferred.iter().map(|d| d.route).collect()
    };
    assert_eq!(routes(&dated), ["employment_type", "employment_type"]);
    dated.employment_type = Some("CONTRACT".into());
    assert_eq!(routes(&dated), ["lifecycle", "correction"]);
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

/// Nothing is done to the record of someone who left: no screen corrects the day they left.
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
            ("exit_date", Some("2025-12-31"), "2025-11-30", "former"),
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
            ("contract_end_date", None, "2027-03-03", "employment_type"),
            ("probation_end_date", None, "2024-06-03", "employment_type"),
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
