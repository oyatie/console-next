// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a workplace or department text means today goes before what it was answered with once: the
//! dry run names a person on file whose place the row no longer means. Names are made up.

use uuid::Uuid;

use super::{World, person, row};
use crate::import::company_review::company_key;
use crate::import::names::answer_key;
use crate::import::plan::{Decisions, ImportRow};

const TEXTS: (&str, &str) = ("The tower", "Field force");

/// Neither person has a change.
const NOBODY: [Vec<&str>; 2] = [Vec::new(), Vec::new()];

/// One of two companies: its row, its head office with a sales department, and its plant.
struct Company {
    row: ImportRow,
    office: Uuid,
    sales: Uuid,
    plant: Uuid,
}

/// Two companies of one name, told apart by registration number, with places of the same names.
/// Somebody of each is in Sales at its head office, where the two texts were answered to mean.
fn companies(setup: bool) -> (World, [Company; 2]) {
    let mut world = World::new(Vec::new());
    world.setup = setup;
    let made = [("E-1", "Kim One", "111"), ("E-2", "Lee Two", "222")].map(|(no, name, brn)| {
        let (office, sales, plant) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut row = row(name, Some(no), name);
        (row.company, row.company_brn) = ("Acme".into(), Some(brn.into()));
        (row.workplace, row.org_unit) = (Some(TEXTS.0.into()), Some(TEXTS.1.into()));
        (row.chosen_workplace, row.chosen_unit) = (Some(office), Some(sales));
        let mut on_file = person(no, name, "ACTIVE");
        (on_file.company, on_file.workplace_id) = ("Acme".into(), Some(office));
        (on_file.org_unit, on_file.org_unit_id) = (Some("Sales".into()), Some(sales));
        world.people.push(on_file);
        for (name, at) in [("Head office", office), ("Plant", plant)] {
            world.workplaces.entry(name.into()).or_default().push(at);
        }
        world.units.entry("Sales".into()).or_default().push(sales);
        world.unit_workplaces.insert(sales, office);
        (world.company_workplaces).insert(company_key(&row), vec![office, plant]);
        Company {
            row,
            office,
            sales,
            plant,
        }
    });
    (world, made)
}

/// The company answers of `companies`, as the operator confirmed them.
fn confirmed(companies: &[Company; 2]) -> Decisions {
    let mut answers = Decisions::default();
    for company in companies {
        (answers.company_map).insert(company_key(&company.row), Some(company.office));
    }
    answers
}

/// The places each person's row changes.
fn listed(world: &World, companies: &[Company; 2], answers: &Decisions) -> [Vec<&'static str>; 2] {
    let rows = companies.each_ref().map(|c| c.row.clone());
    let plan = world.plan(&rows, answers);
    [0, 1].map(|at| {
        assert_eq!(plan[at].employee_id, Some(world.people[at].id));
        plan[at].deferred.iter().map(|d| d.field).collect()
    })
}

#[test]
fn a_text_answered_once_still_means_the_place_on_file() {
    for setup in [false, true] {
        let (world, both) = companies(setup);
        let answers = confirmed(&both);
        assert_eq!(listed(&world, &both, &answers), NOBODY, "{setup}");
        assert_eq!(listed(&world, &both, &Decisions::default()), NOBODY);
    }
}

#[test]
fn this_runs_answer_goes_before_the_earlier_one() {
    for setup in [false, true] {
        let (mut world, both) = companies(setup);
        let one = &both[0];
        let ops = Uuid::new_v4();
        world.units.insert("Ops".into(), vec![ops]);
        world.unit_workplaces.insert(ops, one.office);
        let keys = (
            answer_key(&one.row, TEXTS.0, false),
            answer_key(&one.row, TEXTS.1, true),
        );
        for (workplace, unit, expected) in [
            (Some(one.office), Some(one.sales), vec![]),
            (Some(one.plant), Some(one.sales), vec!["workplace"]),
            (Some(one.office), Some(ops), vec!["org_unit"]),
            // Left unplaced: the text means neither.
            (None, None, vec!["org_unit", "workplace"]),
        ] {
            let mut answers = confirmed(&both);
            answers.workplace_map.insert(keys.0.clone(), workplace);
            answers.unit_map.insert(keys.1.clone(), unit);
            // The other company's people keep what their own text was answered with.
            assert_eq!(
                listed(&world, &both, &answers),
                [expected, vec![]],
                "{setup}"
            );
        }
    }
}

#[test]
fn a_place_registered_under_the_text_goes_before_the_earlier_answer() {
    for setup in [false, true] {
        let (mut world, both) = companies(setup);
        let answers = confirmed(&both);
        let tower = Uuid::new_v4();
        world.workplaces.insert(TEXTS.0.into(), vec![tower]);
        let key = company_key(&both[0].row);
        world.company_workplaces.get_mut(&key).unwrap().push(tower);
        let place = [vec!["workplace"], vec![]];
        assert_eq!(listed(&world, &both, &answers), place, "{setup}");
        // A department of the text's name at another workplace is not what it means at theirs.
        let force = Uuid::new_v4();
        world.units.insert(TEXTS.1.into(), vec![force]);
        world.unit_workplaces.insert(force, tower);
        assert_eq!(listed(&world, &both, &answers), place, "{setup}");
        world.unit_workplaces.insert(force, both[0].office);
        let places = [vec!["org_unit", "workplace"], vec![]];
        assert_eq!(listed(&world, &both, &answers), places, "{setup}");
    }
}

/// On rows that name no workplace, a department name two workplaces have means what was answered.
#[test]
fn two_departments_of_one_name_are_told_apart_by_their_workplace() {
    let (mut world, mut both) = companies(false);
    let (one, other) = (&mut both[0], Uuid::new_v4());
    one.row.workplace = None;
    one.row.org_unit = Some("Sales".into());
    world.units.get_mut("Sales").unwrap().push(other);
    world.unit_workplaces.insert(other, one.plant);
    let key = answer_key(&one.row, "Sales", true);
    let mut answers = confirmed(&both);
    assert_eq!(listed(&world, &both, &answers), NOBODY);
    answers.unit_map.insert(key, Some(other));
    assert_eq!(listed(&world, &both, &answers), [vec!["org_unit"], vec![]]);
    let plan = world.plan(std::slice::from_ref(&both[0].row), &answers);
    let change = &plan[0].deferred[0];
    assert_eq!(
        (change.from.as_deref(), change.to.as_deref()),
        (Some("Head office > Sales"), Some("Plant > Sales"))
    );
}

/// A new person's row is asked which of the two it means, so an answer given once settles neither.
#[test]
fn two_workplaces_of_one_name_go_before_the_earlier_answer() {
    for setup in [false, true] {
        let (mut world, both) = companies(setup);
        let answers = confirmed(&both);
        let towers = [Uuid::new_v4(), Uuid::new_v4()];
        world.workplaces.insert(TEXTS.0.into(), towers.to_vec());
        let key = company_key(&both[0].row);
        (world.company_workplaces.get_mut(&key).unwrap()).extend(towers);
        let place = [vec!["workplace"], vec![]];
        assert_eq!(listed(&world, &both, &answers), place, "{setup}");
        // Somebody at either of them is where the text says.
        world.people[0].workplace_id = Some(towers[1]);
        assert_eq!(listed(&world, &both, &answers)[0], ["org_unit"; 0]);
    }
}

/// Nobody moved: an older file still names the place as it was called then.
#[test]
fn a_place_renamed_since_the_file_is_still_the_place_on_file() {
    for setup in [false, true] {
        let (mut world, mut both) = companies(setup);
        for (company, person) in both.iter_mut().zip(&mut world.people) {
            (company.row.chosen_workplace, company.row.chosen_unit) = (None, None);
            person.workplace_names = vec![TEXTS.0.into(), "Head office".into()];
            person.unit_names = vec![TEXTS.1.into(), "Sales".into()];
        }
        let answers = confirmed(&both);
        assert_eq!(listed(&world, &both, &answers), NOBODY, "{setup}");
        // Another place of the company has the name now: the text means that one.
        let (tower, force) = (Uuid::new_v4(), Uuid::new_v4());
        world.workplaces.insert(TEXTS.0.into(), vec![tower]);
        let key = company_key(&both[0].row);
        world.company_workplaces.get_mut(&key).unwrap().push(tower);
        world.units.insert(TEXTS.1.into(), vec![force]);
        world.unit_workplaces.insert(force, both[0].office);
        let places = [vec!["org_unit", "workplace"], vec![]];
        assert_eq!(listed(&world, &both, &answers), places, "{setup}");
    }
}
