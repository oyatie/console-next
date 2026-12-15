// SPDX-License-Identifier: LicenseRef-Proprietary
//! Where there is only one answer the import gives it unasked: a row naming no legal
//! entity is the tenant's one legal entity's, and a legal entity with one workplace places
//! there a row that names no workplace. A person on file keeps their placement.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::company_review::{SOLE_ENTITY_KEY, company_key};
use crate::import::plan::{Decisions, ImportRow};
use crate::import::review::review_queue;

fn current(key: &str, unit: Option<&str>) -> ImportRow {
    ImportRow {
        org_unit: unit.map(str::to_owned),
        ..row(key, Some(key), "Avery Stone")
    }
}

fn exited(key: &str) -> ImportRow {
    ImportRow {
        status: Some("EXITED".into()),
        exit_date: Some("2025-01-31".into()),
        ..current(key, Some("Old Team"))
    }
}

/// The tenant's one legal entity with `sites` (its primary first) and Sales at the last.
fn tenant(sites: usize) -> (World, Vec<Uuid>, Uuid) {
    let mut world = World::new(Vec::new());
    let sites: Vec<Uuid> = (0..sites).map(|_| Uuid::new_v4()).collect();
    let sales = Uuid::new_v4();
    world.units.insert("Sales".into(), vec![sales]);
    world.unit_workplaces.insert(sales, *sites.last().unwrap());
    world
        .company_workplaces
        .insert(SOLE_ENTITY_KEY.into(), sites.clone());
    (world, sites, sales)
}

fn placed(world: &World, rows: &[ImportRow]) -> Vec<(Option<Uuid>, Option<Uuid>)> {
    let plan = world.plan(rows, &Decisions::default());
    let queue = review_queue(rows, &plan, &[], &|_: &str, _: &str| None);
    assert_eq!(queue.items.len(), 0, "{:?}", queue.items);
    (plan.iter())
        .map(|r| {
            r.new_person
                .as_ref()
                .map(|p| (p.org_unit_id, p.workplace_id))
                .unwrap()
        })
        .collect()
}

#[test]
fn one_legal_entity_with_one_workplace_places_every_row_unasked() {
    let (world, sites, sales) = tenant(1);
    let rows = [current("a", None), current("b", Some("Sales")), exited("c")];
    let site = Some(sites[0]);
    assert_eq!(
        placed(&world, &rows),
        [(None, site), (Some(sales), site), (None, site)]
    );
    // A department the console lacks is still asked about, at the one workplace.
    let plan = world.plan(&[current("d", Some("New Team"))], &Decisions::default());
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!((person.org_unit_id, person.workplace_id), (None, site));
}

#[test]
fn one_legal_entity_with_two_workplaces_uses_its_primary_unless_a_department_says_otherwise() {
    let (world, sites, sales) = tenant(2);
    let rows = [current("a", None), current("b", Some("Sales")), exited("c")];
    let (primary, branch) = (Some(sites[0]), Some(sites[1]));
    assert_eq!(
        placed(&world, &rows),
        [(None, primary), (Some(sales), branch), (None, primary)]
    );
}

#[test]
fn with_several_legal_entities_a_row_naming_none_is_not_filled() {
    let (mut world, _, _) = tenant(1);
    world.company_workplaces.remove(SOLE_ENTITY_KEY);
    let plan = world.plan(&[current("a", None), exited("b")], &Decisions::default());
    let at: Vec<_> = (plan.iter())
        .map(|r| r.new_person.as_ref().unwrap().workplace_id)
        .collect();
    assert_eq!(at, [None, None]);
}

#[test]
fn a_named_legal_entity_with_one_workplace_places_a_row_naming_no_workplace_there() {
    let (mut world, _, _) = tenant(1);
    let site = Uuid::new_v4();
    let named = ImportRow {
        company: "Entity B".into(),
        ..current("a", Some("New Team"))
    };
    let key = company_key(&named);
    world.company_workplaces.insert(key.clone(), vec![site]);
    let mut confirmed = Decisions::default();
    confirmed.company_map.insert(key, Some(site));
    let plan = world.plan(&[named], &confirmed);
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.org_unit_id, person.workplace_id),
        (None, Some(site))
    );
}

#[test]
fn a_person_on_file_keeps_their_placement() {
    let (mut world, _, _) = tenant(1);
    for (number, at) in [("E-1", None), ("E-2", Some(Uuid::new_v4()))] {
        let mut on_file = person(number, "Avery Stone", "ACTIVE");
        on_file.workplace_id = at;
        world.people.push(on_file);
    }
    let rows = [current("E-1", None), current("E-2", None)];
    let plan = world.plan(&rows, &Decisions::default());
    for planned in &plan {
        assert_eq!(
            (planned.new_person.is_none(), planned.refusal_code),
            (true, None)
        );
        let moves: Vec<_> = planned
            .deferred
            .iter()
            .filter(|d| d.field == "company")
            .collect();
        assert!(moves.is_empty(), "{moves:?}");
        assert!(
            planned.diff.iter().all(|c| c.field != "workplace"),
            "{:?}",
            planned.diff
        );
    }
}

#[test]
fn a_reviewed_employer_never_hides_an_unresolved_department() {
    let mut world = World::new(vec![]);
    let home = Uuid::new_v4();
    let mut input = row("company", Some("E-1"), "Avery Stone");
    input.company = "GANATECH".into();
    input.org_unit = None;
    let key = crate::import::company_review::company_key(&input);
    world.company_workplaces.insert(key.clone(), vec![home]);
    let mut decisions = Decisions::default();
    decisions.company_map.insert(key, Some(home));
    assert_eq!(
        world.plan(&[input.clone()], &decisions)[0]
            .new_person
            .as_ref()
            .unwrap()
            .workplace_id,
        Some(home)
    );
    input.org_unit = Some("Missing Team".into());
    let planned = world.plan(&[input], &decisions);
    let person = planned[0].new_person.as_ref().unwrap();
    // At the employer's one workplace, the department still asked about.
    assert_eq!(
        (person.org_unit_id, person.workplace_id),
        (None, Some(home))
    );
    assert_eq!(person.unplaced_reason, Some("unit_unknown"));
}
