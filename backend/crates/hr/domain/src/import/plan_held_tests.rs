// SPDX-License-Identifier: LicenseRef-Proprietary
//! No value a row gives is dropped without a word: what an import does not write is held, with
//! where it is done instead. Names and values are made up.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::company_review::company_key;
use crate::import::facts::STAGED_FACTS;
use crate::import::form::{Again, form_spec};
use crate::import::names::answer_key;
use crate::import::plan::{Decisions, ENTITY_UNDECIDED, ImportRow, LeaveOnFile, PlannedRow};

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

#[test]
fn a_status_the_import_does_not_write_is_held() {
    let mut world = placed();
    let mut row = same();
    for (says, route) in [
        ("EXITED", "exit_case"),
        ("ON_LEAVE", "leave"),
        // No order makes a pending hire of someone who started.
        ("PRE_HIRE", "started"),
    ] {
        row.status = Some(says.into());
        assert_eq!(
            held(&planned(&world, row.clone())),
            [("employment_status", Some("ACTIVE"), says, route)]
        );
    }
    // Someone on leave comes back by an order; a pending hire starts on their hire date.
    for (on_file, route) in [("ON_LEAVE", "lifecycle"), ("PRE_HIRE", "pre_hire")] {
        world.people[0].status = on_file.into();
        row.status = Some("ACTIVE".into());
        assert_eq!(
            held(&planned(&world, row.clone())),
            [("employment_status", Some(on_file), "ACTIVE", route)]
        );
    }
    world.people[0].status = "ACTIVE".into();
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

/// The guide says, column by column, what a later upload does to a person on file, before go-live
/// and after it: this is it. An address, email or note is weighed against the record outside the
/// planner.
#[test]
fn every_column_of_a_person_on_file_does_what_the_guide_says() {
    // The row differs from the record in `key` alone; `recorded`: the record holds a value.
    let differs = |key: &str, recorded: bool, setup: bool| {
        let mut world = placed();
        let mut row = same();
        let mut answers = Decisions::default();
        world.setup = setup;
        let person = &mut world.people[0];
        (person.facts).insert("nationality".into(), "VNM".into());
        if !recorded && matches!(key, "company" | "workplace" | "org_unit") {
            (person.workplace_id, person.org_unit) = (None, None);
            person.company = ENTITY_UNDECIDED.into();
        }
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
                let there = Uuid::new_v4();
                row.company = "Beta".into();
                (world.company_workplaces).insert(company_key(&row), vec![there]);
                (answers.company_map).insert(company_key(&row), Some(there));
                world.workplaces.insert("Beta".into(), vec![there]);
            }
            "workplace" => row.workplace = Some("Plant 2".into()),
            "org_unit" => {
                let sales = Uuid::new_v4();
                row.org_unit = Some("Sales".into());
                world.units.insert("Sales".into(), vec![sales]);
                (world.unit_workplaces).insert(sales, world.workplaces["Plant 2"][0]);
            }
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
            "position" => {
                row.position = Some("Lead".into());
                person.position = recorded.then(|| "Staff".into());
            }
            "phone" => row.has_phone = true,
            "exit_date" => row.exit_date = Some("2026-09-30".into()),
            "contract_end_date" => {
                row.contract_end_date = Some("2027-03-03".into());
                person.contract_end_date = recorded.then(|| "2026-03-03".into());
            }
            "probation_end_date" => {
                row.probation_end_date = Some("2024-06-03".into());
                person.probation_end_date = recorded.then(|| "2024-05-03".into());
            }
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
        world.plan(&[row], &answers).remove(0)
    };
    let written = |plan: &PlannedRow| {
        !plan.diff.is_empty() || !plan.facts.is_empty() || !plan.staged_facts.is_empty()
    };
    for (column, setup) in (form_spec().columns.iter()).flat_map(|c| [(c, false), (c, true)]) {
        let key = column.key.as_str();
        if STAGED_FACTS.contains(&key) {
            continue;
        }
        let (over, first) = (differs(key, true, setup), differs(key, false, setup));
        let says = match column.again {
            Again::Changes => (true, true),
            Again::ChangesThenOnce => (setup, true),
            Again::ChangesThenStays => (setup, setup),
            Again::Once | Again::WhileUnplaced => (false, true),
            Again::Stays | Again::Matches => (false, false),
        };
        assert_eq!((written(&over), written(&first)), says, "{key} {setup}");
        // What is not written is named, or the row says which column differs.
        for (plan, written) in [(&over, says.0), (&first, says.1)] {
            assert!(
                written || !plan.deferred.is_empty() || plan.outcome == "refused",
                "{key} {setup}"
            );
        }
        if column.again == Again::Matches {
            assert_eq!(over.outcome, "refused", "{key}");
        }
    }
}

#[test]
fn import_never_moves_status_unit_or_exit_it_defers_them() {
    let mut on_leave = person("E-1", "김일", "ON_LEAVE");
    on_leave.job = Some("회계".into());
    on_leave.workplace_id = Some(Uuid::new_v4());
    let world = World::new(vec![on_leave]);
    let mut changed = row("f|r2", Some("E-1"), "김일");
    changed.job = Some("인사".into());
    changed.org_unit = Some("총무팀".into());
    changed.exit_date = Some("2026-09-30".into());
    let plan = &world.plan(&[changed], &Decisions::default())[0];
    assert_eq!(plan.outcome, "update");
    assert_eq!(plan.diff.len(), 1);
    assert_eq!(
        (plan.diff[0].field, plan.diff[0].to.as_str()),
        ("job", "인사")
    );
    let routes: Vec<_> = plan.deferred.iter().map(|d| (d.field, d.route)).collect();
    assert_eq!(
        routes,
        [
            ("org_unit", "lifecycle_transfer"),
            ("exit_date", "exit_case")
        ]
    );
}

#[path = "plan_held_people_tests.rs"]
mod people;
