// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a later file's workplace or department text says about somebody on file: read as an import of
//! the row would read it today, then compared with where the person is. Names are made up.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::company_review::{company_key, workplace_entity_key};
use crate::import::plan::{Decisions, ENTITY_UNDECIDED, ImportRow, OnFile};

/// Acme has Plant 1 with the department Desk, Plant 2 with Sales, a Crew in both, and two Yards.
struct Acme {
    world: World,
    one: Uuid,
    two: Uuid,
    desk: Uuid,
}

fn acme(setup: bool) -> Acme {
    let [one, two, desk, sales] = [(); 4].map(|()| Uuid::new_v4());
    let (crews, yards) = (
        [(); 2].map(|()| Uuid::new_v4()),
        [(); 2].map(|()| Uuid::new_v4()),
    );
    let mut world = World::new(Vec::new());
    world.setup = setup;
    (world.workplaces).extend([
        ("Plant 1".into(), vec![one]),
        ("Plant 2".into(), vec![two]),
        ("Yard".into(), yards.to_vec()),
    ]);
    (world.units).extend([
        ("Desk".into(), vec![desk]),
        ("Sales".into(), vec![sales]),
        ("Crew".into(), crews.to_vec()),
    ]);
    (world.unit_workplaces).extend([(desk, one), (sales, two), (crews[0], one), (crews[1], two)]);
    let all = vec![one, two, yards[0], yards[1]];
    for at in &all {
        (world.company_workplaces).insert(workplace_entity_key(*at), all.clone());
    }
    (world.company_workplaces).insert(company_key(&texts(None, None)), all);
    Acme {
        world,
        one,
        two,
        desk,
    }
}

fn texts(workplace: Option<&str>, department: Option<&str>) -> ImportRow {
    ImportRow {
        company: "Acme".into(),
        workplace: workplace.map(Into::into),
        org_unit: department.map(Into::into),
        ..row("f|r2", Some("E-1"), "Kim One")
    }
}

/// Somebody whom nobody placed; whom the file placed at Plant 1, department Desk; or whom HR placed
/// there while the file's "Client site" and "Night shift" wait on the unplaced list.
fn people(acme: &Acme) -> [OnFile; 3] {
    let mut nobody = person("E-1", "Kim One", "ACTIVE");
    (nobody.company, nobody.org_unit) = (ENTITY_UNDECIDED.into(), None);
    nobody.unresolved_workplace = Some("Client site".into());
    nobody.unresolved_org_unit = Some("Night shift".into());
    let mut hand = nobody.clone();
    (hand.company, hand.org_unit) = ("Acme".into(), Some("Desk".into()));
    (hand.workplace_id, hand.org_unit_id) = (Some(acme.one), Some(acme.desk));
    let mut file = hand.clone();
    (file.unresolved_workplace, file.unresolved_org_unit) = (None, None);
    [nobody, file, hand]
}

/// The texts the plan names as changes to handle; "written" when it places the person.
fn named(world: &World, row: &ImportRow) -> Vec<&'static str> {
    let mut answers = Decisions::default();
    if !row.company.is_empty() {
        let first = world.company_workplaces[&company_key(row)][0];
        answers.company_map.insert(company_key(row), Some(first));
    }
    let plan = world.plan(std::slice::from_ref(row), &answers).remove(0);
    let held = plan.deferred.iter().map(|d| d.field);
    let written = plan.first_place.map(|_| "written");
    held.chain(written).filter(|f| *f != "company").collect()
}

/// Five things a text can mean today, for each of the three people.
#[test]
fn a_text_is_named_when_it_means_another_place_or_is_new() {
    const NOT: &[&str] = &[];
    const UNIT: &[&str] = &["org_unit"];
    const PLACE: &[&str] = &["workplace"];
    const WRITTEN: &[&str] = &["written"];
    for setup in [false, true] {
        let mut acme = acme(setup);
        let people = people(&acme);
        for (case, row, expected) in [
            // One place, and another than theirs: named, or written for somebody without one.
            ("another", texts(None, Some("Sales")), [WRITTEN, UNIT, UNIT]),
            (
                "another",
                texts(Some("Plant 2"), None),
                [WRITTEN, PLACE, PLACE],
            ),
            // Their own.
            ("own", texts(None, Some("Desk")), [WRITTEN, NOT, NOT]),
            ("own", texts(Some("Plant 1"), None), [WRITTEN, NOT, NOT]),
            // None, and the text waits already; for the second person it is new.
            ("waits", texts(None, Some("Night shift")), [NOT, UNIT, NOT]),
            ("waits", texts(Some("Client site"), None), [NOT, PLACE, NOT]),
            // None, and a text nobody left.
            ("new", texts(None, Some("Day shift")), [UNIT, UNIT, UNIT]),
            (
                "new",
                texts(Some("Client gate"), None),
                [PLACE, PLACE, PLACE],
            ),
            // Two, neither of them theirs.
            ("two", texts(None, Some("Crew")), [UNIT, UNIT, UNIT]),
            ("two", texts(Some("Yard"), None), [PLACE, PLACE, PLACE]),
        ] {
            for (at, who) in people.iter().enumerate() {
                acme.world.people = vec![who.clone()];
                let seen = named(&acme.world, &row);
                assert_eq!(seen, expected[at], "{case} {at} {setup} {row:?}");
            }
        }
    }
}

/// A waiting department means one of the workplace the row names, or of theirs, once it is opened
/// there; a third workplace's is another team, and the same roster once more stays quiet.
#[test]
fn a_waiting_department_is_read_in_the_workplace_the_row_names() {
    for setup in [false, true] {
        let mut acme = acme(setup);
        let [_, _, hand] = people(&acme);
        let (night, third) = (Uuid::new_v4(), acme.world.workplaces["Yard"][0]);
        acme.world.people = vec![hand];
        let (away, home) = (
            texts(Some("Plant 2"), Some("Night shift")),
            texts(Some("Plant 1"), Some("Night shift")),
        );
        assert_eq!(named(&acme.world, &away), ["workplace"]);
        acme.world.units.insert("Night shift".into(), vec![night]);
        for (at, of_away, of_home) in [
            (acme.two, vec!["org_unit", "workplace"], vec![]),
            (acme.one, vec!["org_unit", "workplace"], vec!["org_unit"]),
            (third, vec!["workplace"], vec![]),
        ] {
            acme.world.unit_workplaces.insert(night, at);
            assert_eq!(named(&acme.world, &away), of_away, "{setup}");
            assert_eq!(named(&acme.world, &home), of_home, "{setup}");
        }
    }
}

/// The waiting department text became a workplace's name: on a row that names no workplace, the cell
/// means that one.
#[test]
fn a_waiting_department_that_names_a_workplace_is_named() {
    let mut acme = acme(false);
    acme.world.people = people(&acme)[1..].to_vec();
    acme.world.people.remove(0);
    let yard = acme.world.workplaces["Yard"][0];
    (acme.world.workplaces).insert("Night shift".into(), vec![yard]);
    let cell = texts(None, Some("Night shift"));
    assert_eq!(named(&acme.world, &cell), ["org_unit"]);
}

/// Another legal entity opened a workplace of the waiting text's name, or two did; the row names
/// none.
#[test]
fn a_waiting_workplace_of_another_legal_entity_is_named() {
    let mut acme = acme(false);
    acme.world.people = people(&acme)[2..].to_vec();
    let row = ImportRow {
        company: String::new(),
        ..texts(Some("Client site"), None)
    };
    assert_eq!(named(&acme.world, &row), [""; 0]);
    let sites = [(); 2].map(|()| Uuid::new_v4());
    for site in sites {
        (acme.world.company_workplaces).insert(workplace_entity_key(site), vec![site]);
    }
    for opened in [&sites[..1], &sites[..]] {
        (acme.world.workplaces).insert("Client site".into(), opened.to_vec());
        assert_eq!(named(&acme.world, &row), ["workplace"]);
    }
}
