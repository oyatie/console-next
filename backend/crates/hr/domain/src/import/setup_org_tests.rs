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
use crate::import::plan::{Decisions, ENTITY_UNDECIDED, ImportRow, OnFile, PlanFacts, PlannedRow};
use crate::import::review::{ReviewQueue, review_queue};

#[derive(Default)]
pub(super) struct Console {
    company_workplaces: BTreeMap<String, Vec<Uuid>>,
    pub(super) entities: Vec<EntityOnFile>,
    units: BTreeMap<String, Vec<Uuid>>,
    unit_workplaces: BTreeMap<Uuid, Uuid>,
    workplaces: BTreeMap<String, Vec<Uuid>>,
    operating: bool,
    people: Vec<OnFile>,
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

    /// Another workplace of the last legal entity, with one department.
    pub(super) fn also(mut self, site: &str, team: &str) -> (Self, Uuid, Uuid) {
        let (at, unit) = (Uuid::new_v4(), Uuid::new_v4());
        if let Some(entity) = self.entities.last_mut() {
            entity.workplaces.push(at);
        }
        self.workplaces.entry(site.into()).or_default().push(at);
        self.units.entry(team.into()).or_default().push(unit);
        self.unit_workplaces.insert(unit, at);
        (self, at, unit)
    }

    /// The console after go-live.
    pub(super) fn operating(mut self) -> Self {
        self.operating = true;
        self
    }

    /// A department placed under no workplace (company-level).
    pub(super) fn with_company_team(mut self, team: &str) -> (Self, Uuid) {
        let unit = Uuid::new_v4();
        self.units.entry(team.into()).or_default().push(unit);
        (self, unit)
    }

    pub(super) fn plan(
        &self,
        rows: &[ImportRow],
        run: Uuid,
    ) -> (Vec<PlannedRow>, SetupOrg, ReviewQueue) {
        self.plan_answered(rows, run, &Decisions::default())
    }

    pub(super) fn plan_answered(
        &self,
        rows: &[ImportRow],
        run: Uuid,
        decisions: &Decisions,
    ) -> (Vec<PlannedRow>, SetupOrg, ReviewQueue) {
        let unit_paths = BTreeMap::new();
        let numbering = Numbering::default();
        let facts = PlanFacts {
            company_workplaces: &self.company_workplaces,
            people: &self.people,
            units: &self.units,
            unit_paths: &unit_paths,
            unit_workplaces: &self.unit_workplaces,
            workplaces: &self.workplaces,
            today: date!(2026 - 10 - 05),
            former_load_open: true,
            numbering: &numbering,
            setup: !self.operating,
            planned_units: None,
        };
        let (plan, answers, setup) =
            setup_plan(rows, &facts, decisions, (&self.entities, form_key), run);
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

/// Before go-live a second upload that fills in the place of people already on file builds the
/// organisation for them, as the first one does for new people.
#[test]
fn people_on_file_nobody_placed_land_in_the_organisation_a_later_sheet_names() {
    let first = row(0, "Synthetic One Co.", Some("Head office"), Some("Sales 1"));
    let console = Console {
        people: vec![OnFile {
            id: Uuid::new_v4(),
            employee_number: first.employee_number.clone(),
            name_key: first.name_key.clone(),
            status: "ACTIVE".into(),
            company: ENTITY_UNDECIDED.into(),
            period_starts: vec![date!(2024 - 03 - 01)],
            rrn_hmac_v2: first.rrn_hmac_v2.clone(),
            ..OnFile::default()
        }],
        ..Console::default()
    };
    let (plan, setup, _) = console.plan(&[first], Uuid::new_v4());
    let place = plan[0].first_place.as_ref().unwrap();
    assert_eq!(
        (plan[0].outcome, plan[0].deferred.len(), plan[0].diff.len()),
        ("update", 0, 3)
    );
    assert_eq!(place.workplace_id, setup.workplaces[0].id);
    assert_eq!(place.org_unit_id, Some(setup.departments[0].id));
    let opened = setup.legal_entities[0].opened.as_deref();
    assert_eq!(opened, Some("2024-03-01"));
}

/// A workplace is planned only for the new people a text places. Then the text means that
/// workplace for the person on file too, whom it was answered to mean another one for.
#[test]
fn a_text_this_run_registers_no_longer_means_what_it_was_answered_with() {
    let (mut console, office, _) = Console::default().with("Acme", "Head office", "Sales");
    let mut known = row(0, "Acme", Some("The tower"), None);
    known.chosen_workplace = Some(office);
    console.people = vec![OnFile {
        id: Uuid::new_v4(),
        name: known.name.clone(),
        name_key: known.name_key.clone(),
        employee_number: known.employee_number.clone(),
        status: "ACTIVE".into(),
        workplace_id: Some(office),
        ..OnFile::default()
    }];
    let new = row(1, "Acme", Some("The tower"), None);
    let run = Uuid::new_v4();
    let named = |rows: &[ImportRow]| {
        let (plan, setup, _) = console.plan(rows, run);
        let fields: Vec<_> = plan[0].deferred.iter().map(|d| d.field).collect();
        (fields.contains(&"workplace"), setup.workplaces.len())
    };
    assert_eq!(named(std::slice::from_ref(&known)), (false, 0));
    assert_eq!(named(&[known, new]), (true, 1));
}
