// SPDX-License-Identifier: LicenseRef-Proprietary
//! The legal entity, workplace and department a later sheet fills in for a person on file whom
//! nobody had placed. Names and values are made up.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::company_review::{company_key, workplace_entity_key};
use crate::import::names::answer_key;
use crate::import::plan::{Decisions, ENTITY_UNDECIDED, ImportRow, PlannedRow};

/// Someone nobody placed; Acme has Plant 1 (its primary) and Plant 2 with the department Sales.
fn unplaced() -> (World, [Uuid; 3]) {
    let [one, two, sales] = [(); 3].map(|()| Uuid::new_v4());
    let mut on_file = person("E-1", "Kim One", "ACTIVE");
    on_file.company = ENTITY_UNDECIDED.into();
    on_file.org_unit = None;
    let mut world = World::new(vec![on_file]);
    (world.workplaces).extend([("Plant 1".into(), vec![one]), ("Plant 2".into(), vec![two])]);
    world.units.insert("Sales".into(), vec![sales]);
    world.unit_workplaces.insert(sales, two);
    (world.company_workplaces).insert(company_key(&filled(None, None)), vec![one, two]);
    (world, [one, two, sales])
}

fn filled(workplace: Option<&str>, department: Option<&str>) -> ImportRow {
    ImportRow {
        company: "Acme".into(),
        workplace: workplace.map(Into::into),
        org_unit: department.map(Into::into),
        ..row("f|r2", Some("E-1"), "Kim One")
    }
}

/// The plan once the operator confirmed which legal entity "Acme" is.
fn planned(world: &World, r: ImportRow) -> PlannedRow {
    let mut answers = Decisions::default();
    let primary = world.company_workplaces[&company_key(&r)][0];
    (answers.company_map).insert(company_key(&r), Some(primary));
    world.plan(&[r], &answers).remove(0)
}

fn changes(plan: &PlannedRow) -> Vec<(&str, Option<&str>, &str)> {
    (plan.diff.iter())
        .map(|d| (d.field, d.from.as_deref(), d.to.as_str()))
        .collect()
}

fn held(plan: &PlannedRow) -> Vec<(&str, &str)> {
    plan.deferred.iter().map(|d| (d.field, d.route)).collect()
}

#[test]
fn a_person_nobody_placed_takes_the_place_the_file_fills_in() {
    let (world, [_, two, sales]) = unplaced();
    let plan = planned(&world, filled(Some("Plant 2"), Some("Sales")));
    assert_eq!((plan.outcome, held(&plan)), ("update", vec![]));
    assert_eq!(
        changes(&plan),
        [
            ("company", None, "Acme"),
            ("workplace", None, "Plant 2"),
            ("org_unit", None, "Sales"),
        ]
    );
    let place = plan.first_place.unwrap();
    assert_eq!((place.workplace_id, place.org_unit_id), (two, Some(sales)));
    assert_eq!(place.hire_date.as_deref(), Some("2024-03-04"));
}

#[test]
fn a_legal_entity_alone_places_at_its_primary_workplace() {
    let (world, [one, ..]) = unplaced();
    let plan = planned(&world, filled(None, None));
    assert_eq!(
        changes(&plan),
        [("company", None, "Acme"), ("workplace", None, "Plant 1")]
    );
    assert_eq!(plan.first_place.unwrap().workplace_id, one);
}

#[test]
fn a_department_nobody_knows_is_held_and_the_workplace_written() {
    let (world, [_, two, _]) = unplaced();
    let plan = planned(&world, filled(Some("Plant 2"), Some("Night shift")));
    assert_eq!(held(&plan), [("org_unit", "placement")]);
    let place = plan.first_place.unwrap();
    assert_eq!(
        (place.workplace_id, place.unresolved_org_unit.as_deref()),
        (two, Some("Night shift"))
    );
}

/// The same roster once more: the texts an earlier file left on the unplaced list wait there
/// already. They count again once one of them is another text, or means a place.
#[test]
fn a_text_that_waits_on_the_unplaced_list_is_no_change() {
    let (mut world, [_, two, _]) = unplaced();
    let on_file = &mut world.people[0];
    on_file.company = "Acme".into();
    on_file.unresolved_org_unit = Some("Night shift".into());
    on_file.unresolved_workplace = Some("Client site".into());
    let same = || filled(Some("Client site"), Some("Night shift"));
    let plan = planned(&world, same());
    assert_eq!((plan.outcome, held(&plan)), ("unchanged", vec![]));

    let other = planned(&world, filled(Some("Client gate"), Some("Day shift")));
    assert_eq!(
        held(&other),
        [("org_unit", "placement"), ("workplace", "placement")]
    );
    world.workplaces.insert("Client site".into(), vec![two]);
    let place = planned(&world, same()).first_place.unwrap();
    assert_eq!(place.workplace_id, two);
}

/// Somebody placed them by hand since: the same texts, answered again or not, say nothing new,
/// until a place bears one of them.
#[test]
fn a_text_that_waited_is_no_change_for_someone_placed_since() {
    let (mut world, [one, two, sales]) = unplaced();
    let on_file = &mut world.people[0];
    on_file.company = "Acme".into();
    (on_file.workplace_id, on_file.org_unit_id) = (Some(two), Some(sales));
    on_file.org_unit = Some("Sales".into());
    on_file.unresolved_org_unit = Some("Night shift".into());
    on_file.unresolved_workplace = Some("Client site".into());
    let row = filled(Some("Client site"), Some("Night shift"));
    let mut nowhere = Decisions::default();
    (nowhere.company_map).insert(company_key(&row), Some(one));
    assert_eq!(planned(&world, row.clone()).outcome, "unchanged");
    (nowhere.workplace_map).insert(answer_key(&row, "Client site", false), None);
    (nowhere.unit_map).insert(answer_key(&row, "Night shift", true), None);
    let plan = world.plan(std::slice::from_ref(&row), &nowhere).remove(0);
    assert_eq!((plan.outcome, held(&plan)), ("unchanged", vec![]));

    let other = planned(&world, filled(Some("Client gate"), Some("Day shift")));
    assert_eq!(held(&other).len(), 2);
    let site = Uuid::new_v4();
    world.workplaces.insert("Client site".into(), vec![site]);
    (world
        .company_workplaces
        .get_mut(&company_key(&row))
        .unwrap())
    .push(site);
    assert_eq!(held(&planned(&world, row)).len(), 1);
}

/// Placed by hand at Plant 1, department Desk; "Client site" and "Night shift" still wait.
fn placed_by_hand() -> (World, [Uuid; 2]) {
    let (mut world, [one, two, _]) = unplaced();
    let desk = Uuid::new_v4();
    world.units.insert("Desk".into(), vec![desk]);
    world.unit_workplaces.insert(desk, one);
    let on_file = &mut world.people[0];
    on_file.company = "Acme".into();
    (on_file.workplace_id, on_file.org_unit_id) = (Some(one), Some(desk));
    on_file.org_unit = Some("Desk".into());
    on_file.unresolved_org_unit = Some("Night shift".into());
    on_file.unresolved_workplace = Some("Client site".into());
    (world, [one, two])
}

/// A department of the waiting name opened at the other workplace the row names, or at both: the
/// text means something now, so the change of the department is named beside the workplace's.
#[test]
fn a_waiting_department_is_named_once_any_workplace_has_it() {
    let (mut world, [one, two]) = placed_by_hand();
    let row = || filled(Some("Plant 2"), Some("Night shift"));
    let moved = ("workplace", "lifecycle_transfer");
    assert_eq!(held(&planned(&world, row())), [moved]);
    let both = [("org_unit", "lifecycle_transfer"), moved];
    let night = [one, two].map(|at| (Uuid::new_v4(), at));
    for opened in [vec![night[1]], night.to_vec()] {
        (world.units).insert("Night shift".into(), opened.iter().map(|u| u.0).collect());
        world.unit_workplaces.extend(opened);
        assert_eq!(held(&planned(&world, row())), both);
    }
    // A workplace of that name, and no department: the cell means the workplace.
    let third = Uuid::new_v4();
    let mut site = placed_by_hand().0;
    site.workplaces.insert("Night shift".into(), vec![third]);
    site.company_workplaces
        .get_mut(&company_key(&row()))
        .unwrap()
        .push(third);
    assert_eq!(held(&planned(&site, row())), both);
    // Two of the name, and nobody placed them yet: they are asked about, not passed over.
    let on_file = &mut world.people[0];
    (on_file.workplace_id, on_file.org_unit_id) = (None, None);
    on_file.org_unit = None;
    let unclear = planned(&world, filled(None, Some("Night shift")));
    assert_eq!(held(&unclear), [("org_unit", "placement")]);
}

/// The waiting text is a workplace of another legal entity since, or of two; the row names none.
#[test]
fn a_waiting_workplace_is_named_once_any_legal_entity_has_it() {
    let (mut world, [one, two]) = placed_by_hand();
    let sites = [(); 2].map(|()| Uuid::new_v4());
    for (at, theirs) in [
        (one, vec![one, two]),
        (two, vec![one, two]),
        (sites[0], sites.to_vec()),
        (sites[1], sites.to_vec()),
    ] {
        (world.company_workplaces).insert(workplace_entity_key(at), theirs);
    }
    let row = ImportRow {
        company: String::new(),
        ..filled(Some("Client site"), None)
    };
    let rows = [row];
    let plan = |world: &World| world.plan(&rows, &Decisions::default()).remove(0);
    assert_eq!(held(&plan(&world)), []);
    for opened in [vec![sites[0]], sites.to_vec()] {
        world.workplaces.insert("Client site".into(), opened);
        assert_eq!(held(&plan(&world)).len(), 1);
    }
}

/// What does not read to one place, or would replace something recorded, stays held.
#[test]
fn an_unclear_place_or_a_recorded_one_is_never_written() {
    let (mut world, _) = unplaced();
    let whole = || filled(Some("Plant 2"), Some("Sales"));
    let both = [
        ("company", "placement"),
        ("org_unit", "placement"),
        ("workplace", "placement"),
    ];
    // Nobody confirmed which legal entity the text means.
    let unconfirmed = world.plan(&[whole()], &Decisions::default()).remove(0);
    assert_eq!(
        (held(&unconfirmed), &unconfirmed.first_place),
        (both.to_vec(), &None)
    );
    // The department sits in another workplace than the one named.
    let torn = planned(&world, filled(Some("Plant 1"), Some("Sales")));
    assert_eq!((held(&torn), &torn.first_place), (both.to_vec(), &None));
    // Another legal entity is on record.
    world.people[0].company = "Beta".into();
    let other = planned(&world, whole());
    assert_eq!((held(&other), &other.first_place), (both.to_vec(), &None));
    // Someone who left.
    world.people[0].company = ENTITY_UNDECIDED.into();
    world.people[0].status = "EXITED".into();
    world.people[0].exit_date = Some(time::macros::date!(2025 - 12 - 31));
    let left = planned(&world, whole());
    assert_eq!(left.first_place, None);
    assert!(held(&left).contains(&("workplace", "former")));
}
