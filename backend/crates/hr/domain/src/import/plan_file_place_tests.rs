// SPDX-License-Identifier: LicenseRef-Proprietary
//! A roster that names its entity and workplace once above the header: each
//! department is matched within that workplace only, a blank department is
//! the workplace itself on first placement, and a department named elsewhere
//! is one to create here, never a person moved to another workplace.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::plan::{Decisions, ImportRow};

const SITE: &str = "Synthetic Site";
const TEAM: &str = "Synthetic Team";

/// A world with the file's workplace (`here`), another workplace (`there`)
/// and a department named `TEAM` in each.
struct Sites {
    world: World,
    here: Uuid,
    team_here: Uuid,
    team_there: Uuid,
}

fn sites() -> Sites {
    let mut world = World::new(vec![]);
    let (here, there) = (Uuid::new_v4(), Uuid::new_v4());
    let (team_here, team_there) = (Uuid::new_v4(), Uuid::new_v4());
    world.workplaces.insert(SITE.into(), vec![here]);
    world.workplaces.insert("Other Site".into(), vec![there]);
    world.units.insert(TEAM.into(), vec![team_there, team_here]);
    world.unit_workplaces.insert(team_here, here);
    world.unit_workplaces.insert(team_there, there);
    Sites {
        world,
        here,
        team_here,
        team_there,
    }
}

fn at_file_place(key: &str, unit: Option<&str>) -> ImportRow {
    ImportRow {
        workplace: Some(SITE.into()),
        org_unit: unit.map(Into::into),
        file_place: true,
        ..row(key, Some(key), "Avery Stone")
    }
}

#[test]
fn a_department_is_matched_in_the_files_workplace_only() {
    let s = sites();
    let planned = s
        .world
        .plan(&[at_file_place("r1", Some(TEAM))], &Decisions::default());
    let person = planned[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.workplace_id, person.org_unit_id),
        (Some(s.here), Some(s.team_here))
    );
    assert_eq!(planned[0].unit_name, None);
}

#[test]
fn a_department_only_another_workplace_has_is_one_to_create_here() {
    let mut s = sites();
    s.world.units.insert(TEAM.into(), vec![s.team_there]);
    let planned = s
        .world
        .plan(&[at_file_place("r1", Some(TEAM))], &Decisions::default());
    let person = planned[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.workplace_id, person.org_unit_id),
        (Some(s.here), None)
    );
    assert_eq!(person.unplaced_reason, Some("unit_unknown"));
    assert_eq!(planned[0].unit_name.as_deref(), Some(TEAM));
    assert_eq!(planned[0].outcome, "insert");
    // An answer naming the other workplace's department is not taken here.
    let mut decisions = Decisions::default();
    decisions.unit_map.insert(TEAM.into(), Some(s.team_there));
    let planned = s.world.plan(&[at_file_place("r1", Some(TEAM))], &decisions);
    assert_eq!(planned[0].outcome, "insert");
    assert_eq!(planned[0].new_person.as_ref().unwrap().org_unit_id, None);
}

#[test]
fn a_blank_department_is_the_workplace_itself_and_an_update_keeps_the_department() {
    let s = sites();
    let planned = s
        .world
        .plan(&[at_file_place("r1", None)], &Decisions::default());
    let person = planned[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.workplace_id, person.org_unit_id),
        (Some(s.here), None)
    );
    assert_eq!(person.unplaced_reason, None);
    let mut on_file = person_on_file();
    on_file.workplace_id = Some(s.here);
    let world = World {
        people: vec![on_file],
        ..sites().world
    };
    let planned = world.plan(&[at_file_place("E-1", None)], &Decisions::default());
    assert_eq!(planned[0].outcome, "unchanged");
    assert!(planned[0].deferred.is_empty(), "{:?}", planned[0].deferred);
}

fn person_on_file() -> crate::import::plan::OnFile {
    crate::import::plan::OnFile {
        name: "Avery Stone".into(),
        name_key: crate::import::cells::name_key("Avery Stone"),
        org_unit: Some(TEAM.into()),
        ..person("E-1", "Avery Stone", "ACTIVE")
    }
}

#[test]
fn the_workplace_is_matched_among_the_confirmed_entitys_workplaces() {
    let mut s = sites();
    let elsewhere = Uuid::new_v4();
    s.world
        .workplaces
        .insert(SITE.into(), vec![elsewhere, s.here]);
    let mut input = at_file_place("r1", Some(TEAM));
    input.company = "Synthetic Entity".into();
    let key = crate::import::company_review::company_key(&input);
    s.world.company_workplaces.insert(key.clone(), vec![s.here]);
    let mut decisions = Decisions::default();
    decisions.company_map.insert(key, Some(s.here));
    let planned = s.world.plan(&[input], &decisions);
    let person = planned[0].new_person.as_ref().unwrap();
    assert_eq!(
        (person.workplace_id, person.org_unit_id),
        (Some(s.here), Some(s.team_here))
    );
}

#[test]
fn an_entity_labelled_alone_places_people_as_an_entity_column_does() {
    let mut s = sites();
    let only_here = Uuid::new_v4();
    s.world.units.insert("Unique Team".into(), vec![only_here]);
    s.world.unit_workplaces.insert(only_here, s.here);
    // The label names the entity and no workplace; the same entity in a column is the reference.
    let labelled = ImportRow {
        workplace: None,
        company: "Synthetic Entity".into(),
        ..at_file_place("r1", Some("Unique Team"))
    };
    let column = ImportRow {
        file_place: false,
        ..labelled.clone()
    };
    let key = crate::import::company_review::company_key(&labelled);
    s.world.company_workplaces.insert(key.clone(), vec![s.here]);
    let mut decisions = Decisions::default();
    decisions.company_map.insert(key, Some(s.here));
    for input in [labelled, column] {
        let planned = s.world.plan(&[input], &decisions);
        let person = planned[0].new_person.as_ref().unwrap();
        assert_eq!(
            (person.workplace_id, person.org_unit_id),
            (Some(s.here), Some(only_here))
        );
    }
}
