// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two legal entities that share names: entity A has the workplaces Head Office and
//! Plant, entity B a Head Office of its own and a department named Plant. A
//! department name is read within the row's legal entity, and within its workplace
//! first; a workplace name within its legal entity; and an operator's answer for one
//! legal entity (or workplace) never places another's people. Synthetic names only.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::plan::{Decisions, ImportRow, PlannedRow};
use crate::import::review::review_queue;

#[path = "plan_answer_scope_tests.rs"]
mod answers;

const A: &str = "Entity A";
const B: &str = "Entity B";
const HEAD: &str = "Head Office";
const PLANT: &str = "Plant";

struct Org {
    world: World,
    decisions: Decisions,
    a_head: Uuid,
    a_plant: Uuid,
    b_head: Uuid,
    a_sales: Uuid,
    b_sales: Uuid,
    b_plant_team: Uuid,
}

fn line(key: &str, company: &str, workplace: Option<&str>, unit: Option<&str>) -> ImportRow {
    ImportRow {
        company: company.into(),
        workplace: workplace.map(Into::into),
        org_unit: unit.map(Into::into),
        ..row(key, Some(key), "Avery Stone")
    }
}

/// The departments are the name index the adapter loads: departments and teams, never a
/// workplace's own unit.
fn org() -> Org {
    let mut world = World::new(vec![]);
    let [a_head, a_plant, b_head] = [(); 3].map(|()| Uuid::new_v4());
    let [a_sales, a_production, b_sales, b_plant_team] = [(); 4].map(|()| Uuid::new_v4());
    world.units.clear();
    world.units.insert("Sales".into(), vec![a_sales, b_sales]);
    world.units.insert("Production".into(), vec![a_production]);
    world.units.insert(PLANT.into(), vec![b_plant_team]);
    for (unit, at) in [
        (a_sales, a_head),
        (a_production, a_plant),
        (b_sales, b_head),
        (b_plant_team, b_head),
    ] {
        world.unit_workplaces.insert(unit, at);
    }
    world.workplaces.insert(HEAD.into(), vec![a_head, b_head]);
    world.workplaces.insert(PLANT.into(), vec![a_plant]);
    let mut decisions = Decisions::default();
    for (company, places) in [(A, vec![a_head, a_plant]), (B, vec![b_head])] {
        let key = crate::import::company_review::company_key(&line("k", company, None, None));
        decisions.company_map.insert(key.clone(), Some(places[0]));
        world.company_workplaces.insert(key, places);
    }
    Org {
        world,
        decisions,
        a_head,
        a_plant,
        b_head,
        a_sales,
        b_sales,
        b_plant_team,
    }
}

fn at(plan: &PlannedRow) -> (Option<Uuid>, Option<Uuid>, Option<&str>) {
    let person = plan.new_person.as_ref().expect("a new person");
    (
        person.org_unit_id,
        person.workplace_id,
        plan.unit_name.as_deref(),
    )
}

#[test]
fn a_department_is_read_within_the_rows_entity_and_workplace() {
    let o = org();
    let plan = o.world.plan(
        &[
            line("a1", A, Some(HEAD), Some("Sales")),
            line("b1", B, Some(HEAD), Some("Sales")),
            // The entity's own name is never a question, with or without a workplace.
            line("a2", A, None, Some("Sales")),
            // A department that shares a workplace's name is that department.
            line("b2", B, None, Some(PLANT)),
            // A workplace with no department is the workplace itself.
            line("a3", A, Some(PLANT), None),
        ],
        &o.decisions,
    );
    assert_eq!(at(&plan[0]), (Some(o.a_sales), Some(o.a_head), None));
    assert_eq!(at(&plan[1]), (Some(o.b_sales), Some(o.b_head), None));
    assert_eq!(at(&plan[2]), (Some(o.a_sales), Some(o.a_head), None));
    assert_eq!(at(&plan[3]), (Some(o.b_plant_team), Some(o.b_head), None));
    assert_eq!(at(&plan[4]), (None, Some(o.a_plant), None));
}

#[test]
fn another_entitys_namesake_is_never_taken() {
    let o = org();
    // Only entity B has a department named Plant; entity A's Plant is a workplace.
    let plan = o
        .world
        .plan(&[line("a1", A, Some(HEAD), Some(PLANT))], &o.decisions);
    assert_eq!(plan[0].outcome, "insert");
    assert_eq!(at(&plan[0]), (None, Some(o.a_head), Some(PLANT)));
    assert_eq!(
        plan[0].new_person.as_ref().unwrap().unplaced_reason,
        Some("unit_unknown")
    );
    // A former employee's workplace at exit is read the same way.
    let mut former = line("a2", A, None, Some("Sales"));
    former.exit_date = Some("2025-12-31".into());
    let plan = o.world.plan(&[former], &o.decisions);
    assert_eq!(
        plan[0].new_person.as_ref().unwrap().workplace_id,
        Some(o.a_head)
    );
}

#[test]
fn with_no_entity_a_shared_name_is_asked_never_picked() {
    let o = org();
    let plan = o.world.plan(
        &[
            line("n1", "", Some(HEAD), None),
            line("n2", "", Some(HEAD), Some("Sales")),
        ],
        &o.decisions,
    );
    assert_eq!(at(&plan[0]), (None, None, None));
    assert_eq!(plan[0].workplace_name.as_deref(), Some(HEAD));
    assert_eq!(at(&plan[1]), (None, None, Some("Sales")));
    assert_eq!(
        plan[1].new_person.as_ref().unwrap().unplaced_reason,
        Some("unit_ambiguous")
    );
}

/// The unit and workplace questions of a plan: `(decision, key, value, rows)`.
fn questions(
    rows: &[ImportRow],
    plan: &[PlannedRow],
) -> Vec<(&'static str, String, String, usize)> {
    review_queue(rows, plan, &[], &|_, _| None)
        .items
        .into_iter()
        .filter_map(|item| {
            let res = item.resolution?;
            matches!(res.decision, "unit_map" | "workplace_map").then(|| {
                (
                    res.decision,
                    res.key,
                    item.value.unwrap_or_default(),
                    item.rows,
                )
            })
        })
        .collect()
}

#[test]
fn an_answer_for_one_entity_never_places_anothers_people() {
    let o = org();
    let rows = [
        line("a1", A, Some(HEAD), Some("Marketing")),
        line("b1", B, Some(HEAD), Some("Marketing")),
        line("a2", A, Some("Main Office"), None),
        line("b2", B, Some("Main Office"), None),
    ];
    let plan = o.world.plan(&rows, &o.decisions);
    let asked = questions(&rows, &plan);
    // In row order: each entity's department question, then each one's workplace question.
    assert_eq!(asked.len(), 4, "one question per entity: {asked:?}");
    assert!(asked.iter().all(|(.., rows)| *rows == 1), "{asked:?}");
    let mut decisions = o.decisions.clone();
    decisions
        .unit_map
        .insert(asked[0].1.clone(), Some(o.a_sales));
    decisions
        .workplace_map
        .insert(asked[2].1.clone(), Some(o.a_head));
    let plan = o.world.plan(&rows, &decisions);
    assert_eq!(at(&plan[0]), (Some(o.a_sales), Some(o.a_head), None));
    assert_eq!(at(&plan[1]), (None, Some(o.b_head), Some("Marketing")));
    assert_eq!(
        plan[2].new_person.as_ref().unwrap().workplace_id,
        Some(o.a_head)
    );
    assert_eq!(plan[3].new_person.as_ref().unwrap().workplace_id, None);
    assert_eq!(plan[3].workplace_name.as_deref(), Some("Main Office"));
    let left = questions(&rows, &plan);
    assert_eq!(
        left.iter()
            .map(|(d, _, v, _)| (*d, v.as_str()))
            .collect::<Vec<_>>(),
        [("unit_map", "Marketing"), ("workplace_map", "Main Office")]
    );
}

#[test]
fn a_bare_answer_from_before_never_places_an_entitys_people() {
    let o = org();
    let mut decisions = o.decisions.clone();
    // An answer keyed by the text alone (an earlier import, or a file with no entity).
    decisions.unit_map.insert("Sales".into(), Some(o.b_sales));
    let plan = o
        .world
        .plan(&[line("a1", A, Some(HEAD), Some("Sales"))], &decisions);
    assert_eq!(at(&plan[0]), (Some(o.a_sales), Some(o.a_head), None));
}

#[test]
fn a_person_on_file_is_never_moved_by_a_namesake() {
    let o = org();
    let mut on_file = person("E-1", "Avery Stone", "ACTIVE");
    on_file.company = B.into();
    on_file.workplace_id = Some(o.b_head);
    on_file.org_unit = Some("Sales".into());
    let world = World {
        people: vec![on_file],
        ..o.world
    };
    let same = line("x", B, Some(HEAD), Some("Sales"));
    let other = line("y", A, Some(HEAD), Some("Sales"));
    for (file, routes) in [
        (same, vec![]),
        (other, vec![("company", "entity_transfer")]),
    ] {
        let file = ImportRow {
            employee_number: Some("E-1".into()),
            ..file
        };
        let plan = &world.plan(&[file], &o.decisions)[0];
        assert_eq!(plan.employee_id, Some(world.people[0].id));
        assert!(plan.diff.is_empty(), "{:?}", plan.diff);
        let found: Vec<_> = plan.deferred.iter().map(|d| (d.field, d.route)).collect();
        assert_eq!(found, routes);
    }
}

#[test]
fn a_row_naming_no_entity_is_read_within_its_workplaces_entity() {
    let mut o = org();
    let a = vec![o.a_head, o.a_plant];
    for (at, places) in [(o.a_head, &a), (o.a_plant, &a), (o.b_head, &vec![o.b_head])] {
        let key = crate::import::company_review::workplace_entity_key(at);
        o.world.company_workplaces.insert(key, places.clone());
    }
    // A's Plant, named as the department too: B's team of that name is never taken.
    let plan = o
        .world
        .plan(&[line("n1", "", Some(PLANT), Some(PLANT))], &o.decisions);
    assert_eq!(plan[0].refusal_code, None, "{:?}", plan[0]);
    assert_eq!(at(&plan[0]), (None, Some(o.a_plant), None));
    // A former employee whose department cell names a workplace left from that workplace.
    let mut former = line("a2", A, None, Some(PLANT));
    former.exit_date = Some("2025-12-31".into());
    let plan = o.world.plan(&[former], &o.decisions);
    assert_eq!(
        plan[0].new_person.as_ref().unwrap().workplace_id,
        Some(o.a_plant)
    );
}
