// SPDX-License-Identifier: LicenseRef-Proprietary
//! In setup the roster builds the organisation it names: new legal entities, workplaces and
//! departments are planned, everyone lands in them, and nothing is asked. People and
//! companies are synthetic.

use std::collections::BTreeMap;

use time::macros::date;
use uuid::Uuid;

use super::{EntityOnFile, SetupOrg, setup_plan};
use crate::import::company_review::{SOLE_ENTITY_KEY, append_company_review};
use crate::import::numbering::Numbering;
use crate::import::plan::{Decisions, ImportRow, PlanFacts, PlannedRow};
use crate::import::review::{ReviewQueue, review_queue};

#[derive(Default)]
pub(super) struct Console {
    company_workplaces: BTreeMap<String, Vec<Uuid>>,
    pub(super) entities: Vec<EntityOnFile>,
    units: BTreeMap<String, Vec<Uuid>>,
    unit_workplaces: BTreeMap<Uuid, Uuid>,
    workplaces: BTreeMap<String, Vec<Uuid>>,
}

impl Console {
    /// A legal entity on file with one workplace and one department.
    pub(super) fn with(mut self, entity: &str, site: &str, team: &str) -> (Self, Uuid, Uuid) {
        let (id, at, unit) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        self.entities.push(EntityOnFile {
            id,
            name: entity.into(),
            registration_numbers: vec![],
            closed: false,
            workplaces: vec![at],
        });
        self.workplaces.entry(site.into()).or_default().push(at);
        self.units.entry(team.into()).or_default().push(unit);
        self.unit_workplaces.insert(unit, at);
        (self, at, unit)
    }

    pub(super) fn plan(
        &self,
        rows: &[ImportRow],
        run: Uuid,
    ) -> (Vec<PlannedRow>, SetupOrg, ReviewQueue) {
        let unit_paths = BTreeMap::new();
        let numbering = Numbering::default();
        let facts = PlanFacts {
            company_workplaces: &self.company_workplaces,
            people: &[],
            units: &self.units,
            unit_paths: &unit_paths,
            unit_workplaces: &self.unit_workplaces,
            workplaces: &self.workplaces,
            today: date!(2026 - 10 - 05),
            former_load_open: true,
            numbering: &numbering,
            setup: true,
        };
        let (plan, answers, setup) = setup_plan(
            rows,
            &facts,
            &Decisions::default(),
            (&self.entities, form_key),
            run,
        );
        let none = |_: &str, _: &str| None;
        let mut queue = review_queue(rows, &plan, &[], &none);
        append_company_review(&mut queue, rows, &plan, &answers, &none);
        (plan, setup, queue)
    }
}

/// The test's corporate form: "Co." and "Corp." are the same company.
fn form_key(name: &str) -> String {
    let name = name.replace("Corp.", "Co.");
    name.split_whitespace().collect::<String>().to_lowercase()
}

pub(super) fn row(n: usize, entity: &str, site: Option<&str>, team: Option<&str>) -> ImportRow {
    ImportRow {
        source_key: format!("r{n}"),
        sheet: "Roster".into(),
        row: i32::try_from(n).unwrap() + 2,
        name: format!("Synthetic Person {n}"),
        name_key: format!("syntheticperson{n}"),
        company: entity.into(),
        employee_number: Some(format!("S-{n}")),
        hire_date: Some(format!("2024-03-{:02}", n + 1)),
        workplace: site.map(str::to_owned),
        org_unit: team.map(str::to_owned),
        rrn_hmac_v2: Some(format!("rrn:{n}").into_bytes()),
        ..ImportRow::default()
    }
}

pub(super) fn placed(plan: &[PlannedRow]) -> Vec<(Option<Uuid>, Option<Uuid>)> {
    (plan.iter())
        .map(|r| {
            let p = r.new_person.as_ref().unwrap();
            (p.workplace_id, p.org_unit_id)
        })
        .collect()
}

fn two_entities() -> Vec<ImportRow> {
    vec![
        row(0, "Synthetic One Co.", Some("Head office"), Some("Sales 1")),
        row(1, "Synthetic One Co.", Some("Head office"), Some("Sales 1")),
        row(2, "Synthetic Two Co.", Some("Head office"), Some("Sales 1")),
        row(3, "Synthetic Two Co.", Some("Head office"), None),
    ]
}

#[test]
fn an_empty_console_takes_two_legal_entities_with_the_same_workplace_and_team_names_as_distinct() {
    let run = Uuid::new_v4();
    let (plan, setup, queue) = Console::default().plan(&two_entities(), run);
    assert_eq!(queue.items.len(), 0, "{:?}", queue.items);
    assert_eq!(
        (
            setup.legal_entities.len(),
            setup.workplaces.len(),
            setup.departments.len()
        ),
        (2, 2, 2)
    );
    let at = placed(&plan);
    assert!(at.iter().all(|(w, _)| w.is_some()), "{at:?}");
    assert_eq!(at[0], at[1]);
    assert_ne!(at[0].0, at[2].0, "each legal entity has its own workplace");
    assert_ne!(at[0].1, at[2].1, "each legal entity has its own team");
    assert_eq!(at[3], (at[2].0, None));
    // Each team sits in its own legal entity's workplace, and each record dates from its first hire.
    for d in &setup.departments {
        let w = setup
            .workplaces
            .iter()
            .find(|w| w.id == d.workplace_id)
            .unwrap();
        assert!(
            setup
                .legal_entities
                .iter()
                .any(|e| e.id == w.legal_entity_id)
        );
    }
    let first = &setup
        .workplaces
        .iter()
        .find(|w| Some(w.id) == at[0].0)
        .unwrap();
    assert_eq!(first.opened.as_deref(), Some("2024-03-01"));
    // The same file plans the same ids.
    assert_eq!(Console::default().plan(&two_entities(), run).1, setup);
}

#[test]
fn records_on_file_bind_silently_so_a_second_run_creates_nothing() {
    let (console, at, unit) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    let (console, other_at, other_unit) =
        console.with("Synthetic Two Co.", "Head office", "Sales 1");
    let (plan, setup, queue) = console.plan(&two_entities(), Uuid::new_v4());
    assert_eq!(queue.items.len(), 0, "{:?}", queue.items);
    assert!(setup.is_empty(), "{setup:?}");
    assert_eq!(
        placed(&plan),
        [
            (Some(at), Some(unit)),
            (Some(at), Some(unit)),
            (Some(other_at), Some(other_unit)),
            (Some(other_at), None)
        ]
    );
}

#[test]
fn a_new_team_under_a_known_workplace_is_created_there_only() {
    let (console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "People team");
    let rows = [row(
        0,
        "Synthetic One Co.",
        Some("Head office"),
        Some("Sales division > Sales 1"),
    )];
    let (plan, setup, queue) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(queue.items.len(), 0, "{:?}", queue.items);
    assert!(setup.legal_entities.is_empty() && setup.workplaces.is_empty());
    let [division, team] = &setup.departments[..] else {
        panic!("{setup:?}")
    };
    assert_eq!(
        (division.parent_id, team.parent_id),
        (None, Some(division.id))
    );
    assert!(setup.departments.iter().all(|d| d.workplace_id == at));
    assert_eq!(placed(&plan), [(Some(at), Some(team.id))]);
}

#[test]
fn a_legal_entity_naming_no_workplace_gets_one_under_its_own_name() {
    let rows = [row(0, "Synthetic One Co.", None, None)];
    let (plan, setup, _) = Console::default().plan(&rows, Uuid::new_v4());
    assert_eq!(setup.workplaces.len(), 1);
    assert_eq!(setup.workplaces[0].name, "Synthetic One Co.");
    assert_eq!(placed(&plan), [(Some(setup.workplaces[0].id), None)]);
}

#[test]
fn a_name_two_legal_entities_bear_is_asked_once_and_nothing_is_created() {
    let (console, _, _) = Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    let (console, _, _) = console.with("Synthetic One Co.", "Branch office", "Sales 1");
    let rows = [
        row(0, "Synthetic One Co.", Some("Head office"), Some("Sales 1")),
        row(1, "Synthetic One Co.", Some("Head office"), Some("Sales 1")),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert!(setup.is_empty(), "{setup:?}");
    assert!(placed(&plan).iter().all(|(w, _)| w.is_none()));
}

fn numbered(mut row: ImportRow, number: &str) -> ImportRow {
    row.company_brn = Some(number.into());
    row
}

#[test]
fn a_registration_number_binds_before_a_name() {
    let (mut console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    console.entities[0].registration_numbers = vec!["1018100001".into()];
    let rows = [
        // The number on file, under another spelling of the name: that legal entity.
        numbered(
            row(0, "Synthetic First", Some("Head office"), None),
            "101-81-00001",
        ),
        // The name on file with another number: not that one, and not a second of its name.
        numbered(
            row(1, "Synthetic One Co.", Some("Head office"), None),
            "202-81-00002",
        ),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert!(setup.is_empty(), "{setup:?}");
    assert_eq!(placed(&plan), [(Some(at), None), (None, None)]);
}

#[test]
fn two_numbers_sharing_a_name_are_two_new_legal_entities() {
    let rows = [
        numbered(
            row(0, "Synthetic One Co.", Some("Head office"), None),
            "101-81-00001",
        ),
        numbered(
            row(1, "Synthetic One Co.", Some("Head office"), None),
            "202-81-00002",
        ),
    ];
    let (plan, setup, _) = Console::default().plan(&rows, Uuid::new_v4());
    assert_eq!((setup.legal_entities.len(), setup.workplaces.len()), (2, 2));
    let at = placed(&plan);
    assert_ne!(at[0].0, at[1].0);
}

#[test]
fn spellings_of_one_corporate_name_are_one_new_legal_entity() {
    let run = Uuid::new_v4();
    let rows = [
        row(0, "Synthetic One Co.", Some("Head office"), None),
        row(1, "Synthetic  One Corp.", Some("Head office"), None),
    ];
    let (plan, setup, _) = Console::default().plan(&rows, run);
    assert_eq!(setup.legal_entities.len(), 1, "{setup:?}");
    assert_eq!(placed(&plan)[0], placed(&plan)[1]);
    // Its id comes from the name as compared, so either spelling alone plans the same one.
    let (_, alone, _) = Console::default().plan(&rows[1..], run);
    assert_eq!(alone.legal_entities[0].id, setup.legal_entities[0].id);
}

#[test]
fn a_closed_legal_entitys_name_plans_no_open_duplicate() {
    let (mut console, _, _) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    console.entities[0].closed = true;
    let rows = [row(
        0,
        "Synthetic One Co.",
        Some("Head office"),
        Some("Sales 1"),
    )];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert!(setup.is_empty(), "{setup:?}");
    assert_eq!(placed(&plan), [(None, None)]);
}

#[test]
fn a_row_naming_no_legal_entity_is_not_put_in_the_one_on_file_while_another_is_created() {
    let (mut console, at, _) =
        Console::default().with("Synthetic One Co.", "Head office", "Sales 1");
    console
        .company_workplaces
        .insert(SOLE_ENTITY_KEY.into(), vec![at]);
    let blank = [row(0, "", None, None)];
    assert_eq!(
        placed(&console.plan(&blank, Uuid::new_v4()).0),
        [(Some(at), None)]
    );
    let rows = [
        blank[0].clone(),
        row(1, "Synthetic Two Co.", Some("Head office"), None),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert_eq!(setup.legal_entities.len(), 1);
    assert_eq!(placed(&plan)[0], (None, None));
}

fn site(setup: &SetupOrg, name: &str) -> Uuid {
    (setup.workplaces.iter())
        .find(|w| w.name == name)
        .unwrap_or_else(|| panic!("no planned workplace {name}"))
        .id
}

/// A department cell naming the row's own workplace is that workplace (the site level), also once
/// another workplace's rows plan a department of that name: the second reading never moves the
/// row's people into the other workplace's department, nor refuses them as a conflict.
#[test]
fn a_department_cell_naming_its_own_workplace_stays_at_that_workplace() {
    let rows = vec![
        row(
            0,
            "Synthetic One Co.",
            Some("North office"),
            Some("North office"),
        ),
        row(
            1,
            "Synthetic One Co.",
            Some("South plant"),
            Some("North office"),
        ),
        row(
            2,
            "Synthetic One Co.",
            Some("North office"),
            Some("North office"),
        ),
    ];
    let (plan, setup, queue) = Console::default().plan(&rows, Uuid::new_v4());
    let refused: Vec<_> = plan.iter().filter_map(|r| r.refusal_code).collect();
    assert!(refused.is_empty(), "{refused:?}");
    assert!(queue.items.is_empty(), "{:?}", queue.items);
    let (north, south) = (site(&setup, "North office"), site(&setup, "South plant"));
    let at = placed(&plan);
    assert_eq!(at[0], (Some(north), None));
    assert_eq!(at[2], (Some(north), None));
    assert_eq!(at[1].0, Some(south));
    let team = setup.departments.iter().find(|d| Some(d.id) == at[1].1);
    assert_eq!(
        team.map(|d| (d.workplace_id, d.name.as_str())),
        Some((south, "North office"))
    );
}

/// One department name under two workplaces of one legal entity is two departments, each at its own workplace.
#[test]
fn one_department_name_under_two_workplaces_is_two_departments() {
    let rows = vec![
        row(0, "Synthetic One Co.", Some("North office"), Some("Sales")),
        row(1, "Synthetic One Co.", Some("South plant"), Some("Sales")),
    ];
    let (plan, setup, queue) = Console::default().plan(&rows, Uuid::new_v4());
    assert!(plan.iter().all(|r| r.refusal_code.is_none()));
    assert!(queue.items.is_empty(), "{:?}", queue.items);
    let at = placed(&plan);
    assert_eq!(at[0].0, Some(site(&setup, "North office")));
    assert_eq!(at[1].0, Some(site(&setup, "South plant")));
    assert_ne!(at[0].1, at[1].1);
    assert!(at.iter().all(|(_, unit)| unit.is_some()));
}

/// In setup a department text is read within the row's own workplace: a department of that name
/// only another workplace has (on file here) is never a conflict that holds the row back; the
/// row's workplace gets a department of its own.
#[test]
fn in_setup_a_department_only_another_workplace_has_is_created_at_the_rows_own() {
    let (console, north, sales) =
        Console::default().with("Synthetic One Co.", "North office", "Sales");
    let rows = vec![
        row(0, "Synthetic One Co.", Some("North office"), Some("Sales")),
        row(1, "Synthetic One Co.", Some("South plant"), Some("Sales")),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    let refused: Vec<_> = plan.iter().filter_map(|r| r.refusal_code).collect();
    assert!(refused.is_empty(), "{refused:?}");
    let at = placed(&plan);
    assert_eq!(at[0], (Some(north), Some(sales)));
    let south = site(&setup, "South plant");
    assert_eq!(at[1].0, Some(south));
    let team = setup.departments.iter().find(|d| Some(d.id) == at[1].1);
    assert_eq!(
        team.map(|d| (d.workplace_id, d.name.as_str())),
        Some((south, "Sales"))
    );
}
