// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department cell may state where the department sits, outermost first
//! (`Sales Division > Sales 1`). A path that leads to exactly one department binds it;
//! one whose last department sits elsewhere, or that leads to several, stays the
//! department question with its candidates; one that leads nowhere is carried for the
//! setup that creates departments.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::names::candidates;
use crate::import::plan::{Decisions, ImportRow};

fn at(key: &str, number: &str, text: &str) -> ImportRow {
    ImportRow {
        org_unit: Some(text.into()),
        ..row(key, Some(number), "Avery Stone")
    }
}

/// A tenant whose Sales Division holds Sales 1, and whose Marketing holds another Sales 1.
fn tenant() -> (World, Uuid, Uuid) {
    let mut world = World::new(Vec::new());
    let (sales, marketing) = (Uuid::new_v4(), Uuid::new_v4());
    world.units.insert("Sales 1".into(), vec![sales, marketing]);
    world
        .unit_paths
        .insert("Sales Division > Sales 1".into(), vec![sales]);
    world
        .unit_paths
        .insert("Marketing > Sales 1".into(), vec![marketing]);
    (world, sales, marketing)
}

#[test]
fn a_path_that_leads_to_one_department_binds_it_whatever_its_separators() {
    let (world, sales, _) = tenant();
    for text in [
        "Sales Division > Sales 1",
        "Sales Division›Sales 1",
        " Sales Division ＞ Sales 1 ",
    ] {
        let plan = world.plan(&[at("a", "a", text)], &Decisions::default());
        let person = plan[0].new_person.as_ref().unwrap();
        assert_eq!(person.org_unit_id, Some(sales), "{text}");
        assert_eq!(person.org_unit.as_deref(), Some("Sales 1"));
        assert_eq!(person.org_unit_path, ["Sales Division", "Sales 1"]);
        assert_eq!(person.unplaced_reason, Some("workplace_unknown"));
    }
}

#[test]
fn a_path_whose_department_sits_under_another_division_stays_a_one_click_candidate() {
    let mut world = World::new(Vec::new());
    let marketing = Uuid::new_v4();
    world.units.insert("Sales 1".into(), vec![marketing]);
    world
        .unit_paths
        .insert("Marketing > Sales 1".into(), vec![marketing]);
    let text = "Sales Division > Sales 1";
    let plan = world.plan(&[at("a", "a", text)], &Decisions::default());
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!(person.org_unit_id, None);
    assert_eq!(person.unresolved_org_unit.as_deref(), Some(text));
    assert_eq!(plan[0].unit_name.as_deref(), Some(text));
    let offered = candidates(text, &world.units);
    assert_eq!(
        offered.iter().map(|c| (c.id, c.basis)).collect::<Vec<_>>(),
        [(marketing, "path")]
    );
}

#[test]
fn a_path_that_leads_to_several_departments_binds_the_one_in_the_rows_workplace_or_entity() {
    let mut world = World::new(Vec::new());
    let (east, west) = (Uuid::new_v4(), Uuid::new_v4());
    let (east_site, west_site) = (Uuid::new_v4(), Uuid::new_v4());
    world
        .unit_paths
        .insert("Sales Division > Sales 1".into(), vec![east, west]);
    world
        .unit_workplaces
        .extend([(east, east_site), (west, west_site)]);
    world.workplaces.insert("East Site".into(), vec![east_site]);
    let anywhere = at("a", "a", "Sales Division > Sales 1");
    let at_east = ImportRow {
        workplace: Some("East Site".into()),
        ..at("b", "b", "Sales Division > Sales 1")
    };
    // A confirmed legal entity whose one workplace is the East site scopes the path too.
    let of_east = ImportRow {
        company: "East Co".into(),
        ..at("c", "c", "Sales Division > Sales 1")
    };
    let key = crate::import::company_review::company_key(&of_east);
    world
        .company_workplaces
        .insert(key.clone(), vec![east_site]);
    let mut confirmed = Decisions::default();
    confirmed.company_map.insert(key, Some(Uuid::new_v4()));
    let plan = world.plan(&[anywhere, at_east, of_east], &confirmed);
    let person = |i: usize| plan[i].new_person.as_ref().unwrap();
    assert_eq!(person(0).org_unit_id, None);
    assert_eq!(person(0).unplaced_reason, Some("unit_ambiguous"));
    for i in [1, 2] {
        let placed = (person(i).org_unit_id, person(i).workplace_id);
        assert_eq!(placed, (Some(east), Some(east_site)), "row {i}");
    }
}

#[test]
fn a_path_that_leads_nowhere_is_carried_whole() {
    let (world, _, _) = tenant();
    let text = "New Division > New Team";
    let plan = world.plan(&[at("a", "a", text)], &Decisions::default());
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.org_unit_id, person.unresolved_org_unit.as_deref()),
        (None, Some(text))
    );
    assert_eq!(person.org_unit_path, ["New Division", "New Team"]);
    assert_eq!(person.unplaced_reason, Some("unit_unknown"));
}

#[test]
fn a_department_whose_own_name_holds_the_separator_is_bound_by_that_name() {
    let mut world = World::new(Vec::new());
    let lab = Uuid::new_v4();
    world.units.insert("R&D > Lab".into(), vec![lab]);
    world
        .unit_paths
        .insert("R&D > Lab".into(), vec![Uuid::new_v4()]);
    let plan = world.plan(&[at("a", "a", "R&D > Lab")], &Decisions::default());
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.org_unit_id, person.org_unit.as_deref()),
        (Some(lab), Some("R&D > Lab"))
    );
    assert_eq!(person.org_unit_path, ["R&D > Lab"]);
}

#[test]
fn reimporting_a_persons_unchanged_path_changes_nothing_and_another_path_does() {
    let (mut world, sales, marketing) = tenant();
    for (number, unit) in [("E-1", sales), ("E-2", marketing)] {
        let mut on_file = person(number, "Avery Stone", "ACTIVE");
        (on_file.org_unit, on_file.org_unit_id) = (Some("Sales 1".into()), Some(unit));
        world.people.push(on_file);
    }
    let rows = [
        at("a", "E-1", "Sales Division > Sales 1"),
        at("b", "E-2", "Sales Division > Sales 1"),
    ];
    let plan = world.plan(&rows, &Decisions::default());
    let moved = |i: usize| plan[i].deferred.iter().any(|d| d.field == "org_unit");
    assert!(!moved(0), "{:?}", plan[0].deferred);
    assert!(moved(1), "{:?}", plan[1].deferred);
}

#[test]
fn a_former_employee_keeps_the_cells_text_and_its_path() {
    let row = ImportRow {
        status: Some("EXITED".into()),
        exit_date: Some("2025-01-31".into()),
        ..at("a", "a", "Sales Division > Sales 9")
    };
    let plan = World::new(Vec::new()).plan(&[row], &Decisions::default());
    let person = plan[0].new_person.as_ref().unwrap();
    assert_eq!(person.org_unit.as_deref(), Some("Sales Division > Sales 9"));
    assert_eq!(person.org_unit_path, ["Sales Division", "Sales 9"]);
}

/// Two legal entities may each have a Sales Division > Sales 1: two distinct teams.
#[test]
fn a_path_resolves_within_the_rows_legal_entity_and_without_one_is_asked_once() {
    let mut world = World::new(Vec::new());
    let (team_a, team_b) = (Uuid::new_v4(), Uuid::new_v4());
    let (site_a, site_b) = (Uuid::new_v4(), Uuid::new_v4());
    world
        .unit_paths
        .insert("Sales Division > Sales 1".into(), vec![team_a, team_b]);
    world
        .unit_workplaces
        .extend([(team_a, site_a), (team_b, site_b)]);
    let mut confirmed = Decisions::default();
    let mut rows = Vec::new();
    for (entity, site) in [("Entity A", site_a), ("Entity B", site_b)] {
        let row = ImportRow {
            company: entity.into(),
            ..at(entity, entity, "Sales Division > Sales 1")
        };
        let key = crate::import::company_review::company_key(&row);
        world.company_workplaces.insert(key.clone(), vec![site]);
        confirmed.company_map.insert(key, Some(Uuid::new_v4()));
        rows.push(row);
    }
    rows.extend(["x", "y"].map(|k| at(k, k, "Sales Division > Sales 1")));
    // A person on file in Entity A's team, re-imported with no entity: no department change.
    let mut on_file = person("E-9", "Blair Reed", "ACTIVE");
    (on_file.org_unit, on_file.org_unit_id) = (Some("Sales 1".into()), Some(team_a));
    let mut again = at("z", "E-9", "Sales Division > Sales 1");
    again.name = on_file.name.clone();
    again.name_key = crate::import::cells::name_key(&again.name);
    rows.push(again);
    world.people.push(on_file);
    let plan = world.plan(&rows, &confirmed);
    assert_eq!(
        (plan[4].new_person.is_none(), plan[4].refusal_code),
        (true, None)
    );
    assert!(
        plan[4].deferred.iter().all(|d| d.field != "org_unit"),
        "{:?}",
        plan[4].deferred
    );
    let unit = |i: usize| plan[i].new_person.as_ref().unwrap().org_unit_id;
    assert_eq!((unit(0), unit(1)), (Some(team_a), Some(team_b)));
    assert_eq!((unit(2), unit(3)), (None, None));
    let queue = crate::import::review::review_queue(&rows, &plan, &[], &|_: &str, _: &str| None);
    let asked: Vec<_> = (queue.items.iter())
        .filter(|item| item.field == Some("org_unit"))
        .map(|item| (item.value.as_deref(), item.rows))
        .collect();
    assert_eq!(asked, [(Some("Sales Division > Sales 1"), 2)]);
    // The answer, given for the text, settles the two rows asked and moves no one else.
    confirmed
        .unit_map
        .insert("Sales Division > Sales 1".into(), Some(team_a));
    let answered = world.plan(&rows, &confirmed);
    let unit = |i: usize| answered[i].new_person.as_ref().unwrap().org_unit_id;
    let refused: Vec<_> = answered[..4]
        .iter()
        .filter_map(|r| r.refusal_code)
        .collect();
    assert_eq!(refused, Vec::<&str>::new());
    assert_eq!(
        [unit(0), unit(1), unit(2), unit(3)],
        [team_a, team_b, team_a, team_a].map(Some)
    );
    confirmed
        .unit_map
        .insert("Sales Division > Sales 1".into(), None);
    let left = world.plan(&rows, &confirmed);
    let unit = |i: usize| left[i].new_person.as_ref().unwrap().org_unit_id;
    assert_eq!(
        [unit(0), unit(1), unit(2), unit(3)],
        [Some(team_a), Some(team_b), None, None]
    );
}

/// A former employee's workplace at exit is never another legal entity's, whatever
/// department path the row gives.
#[test]
fn a_former_employees_path_in_another_legal_entity_never_gives_that_entitys_workplace() {
    let mut world = World::new(Vec::new());
    let (team_a, site_a, site_b) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    world
        .unit_paths
        .insert("Sales Division > Sales 1".into(), vec![team_a]);
    world.unit_workplaces.insert(team_a, site_a);
    let row = ImportRow {
        company: "Entity B".into(),
        status: Some("EXITED".into()),
        exit_date: Some("2025-01-31".into()),
        ..at("a", "a", "Sales Division > Sales 1")
    };
    let key = crate::import::company_review::company_key(&row);
    world.company_workplaces.insert(key.clone(), vec![site_b]);
    let mut confirmed = Decisions::default();
    confirmed.company_map.insert(key, Some(Uuid::new_v4()));
    let plan = world.plan(&[row], &confirmed);
    let person = plan[0].new_person.as_ref().unwrap();
    // Their own legal entity's one workplace.
    assert_eq!(
        (person.org_unit_id, person.workplace_id),
        (None, Some(site_b))
    );
}
