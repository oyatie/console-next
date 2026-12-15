// SPDX-License-Identifier: LicenseRef-Proprietary
//! In setup the roster builds the organisation it names: new legal entities, workplaces and
//! departments are planned, everyone lands in them, and nothing is asked. People and
//! companies are synthetic.

use std::collections::BTreeMap;

use time::macros::date;
use uuid::Uuid;

use super::{EntityOnFile, SetupOrg, setup_plan};
use crate::import::company_review::append_company_review;
use crate::import::numbering::Numbering;
use crate::import::plan::{Decisions, ImportRow, PlanFacts, PlannedRow};
use crate::import::review::{ReviewQueue, review_queue};

#[derive(Default)]
struct Console {
    entities: Vec<EntityOnFile>,
    units: BTreeMap<String, Vec<Uuid>>,
    unit_workplaces: BTreeMap<Uuid, Uuid>,
    workplaces: BTreeMap<String, Vec<Uuid>>,
}

impl Console {
    /// A legal entity on file with one workplace and one department.
    fn with(mut self, entity: &str, site: &str, team: &str) -> (Self, Uuid, Uuid) {
        let (id, at, unit) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        self.entities.push(EntityOnFile {
            id,
            name: entity.into(),
            workplaces: vec![at],
        });
        self.workplaces.entry(site.into()).or_default().push(at);
        self.units.entry(team.into()).or_default().push(unit);
        self.unit_workplaces.insert(unit, at);
        (self, at, unit)
    }

    fn plan(&self, rows: &[ImportRow], run: Uuid) -> (Vec<PlannedRow>, SetupOrg, ReviewQueue) {
        let (company_workplaces, unit_paths) = (BTreeMap::new(), BTreeMap::new());
        let numbering = Numbering::default();
        let facts = PlanFacts {
            company_workplaces: &company_workplaces,
            people: &[],
            units: &self.units,
            unit_paths: &unit_paths,
            unit_workplaces: &self.unit_workplaces,
            workplaces: &self.workplaces,
            today: date!(2026 - 10 - 05),
            former_load_open: true,
            numbering: &numbering,
        };
        let (plan, answers, setup) =
            setup_plan(rows, &facts, &Decisions::default(), &self.entities, run);
        let none = |_: &str, _: &str| None;
        let mut queue = review_queue(rows, &plan, &[], &none);
        append_company_review(&mut queue, rows, &plan, &answers, &none);
        (plan, setup, queue)
    }
}

fn row(n: usize, entity: &str, site: Option<&str>, team: Option<&str>) -> ImportRow {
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

fn placed(plan: &[PlannedRow]) -> Vec<(Option<Uuid>, Option<Uuid>)> {
    (plan.iter())
        .map(|r| {
            let p = r.new_person.as_ref().unwrap();
            (p.workplace_id, p.org_unit_id)
        })
        .collect()
}

fn two_entities() -> Vec<ImportRow> {
    vec![
        row(0, "주식회사 하나", Some("본사"), Some("영업1팀")),
        row(1, "주식회사 하나", Some("본사"), Some("영업1팀")),
        row(2, "주식회사 둘", Some("본사"), Some("영업1팀")),
        row(3, "주식회사 둘", Some("본사"), None),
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
    let (console, at, unit) = Console::default().with("주식회사 하나", "본사", "영업1팀");
    let (console, other_at, other_unit) = console.with("주식회사 둘", "본사", "영업1팀");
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
    let (console, at, _) = Console::default().with("주식회사 하나", "본사", "인사팀");
    let rows = [row(
        0,
        "주식회사 하나",
        Some("본사"),
        Some("영업본부 > 영업1팀"),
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
    let rows = [row(0, "주식회사 하나", None, None)];
    let (plan, setup, _) = Console::default().plan(&rows, Uuid::new_v4());
    assert_eq!(setup.workplaces.len(), 1);
    assert_eq!(setup.workplaces[0].name, "주식회사 하나");
    assert_eq!(placed(&plan), [(Some(setup.workplaces[0].id), None)]);
}

#[test]
fn a_name_two_legal_entities_bear_is_asked_once_and_nothing_is_created() {
    let (console, _, _) = Console::default().with("주식회사 하나", "본사", "영업1팀");
    let (console, _, _) = console.with("주식회사 하나", "지점", "영업1팀");
    let rows = [
        row(0, "주식회사 하나", Some("본사"), Some("영업1팀")),
        row(1, "주식회사 하나", Some("본사"), Some("영업1팀")),
    ];
    let (plan, setup, _) = console.plan(&rows, Uuid::new_v4());
    assert!(setup.is_empty(), "{setup:?}");
    assert!(placed(&plan).iter().all(|(w, _)| w.is_none()));
}
