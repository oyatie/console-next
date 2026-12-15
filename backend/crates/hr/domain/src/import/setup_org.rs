// SPDX-License-Identifier: LicenseRef-Proprietary
//! While a tenant sets up, a roster builds the organisation it names. A legal entity,
//! workplace or department the file names and the console lacks is planned as a new record,
//! and the rows are planned against the console as it will be, so nothing about them is
//! asked. A legal entity is found by its business registration number when the row gives
//! one, else by its name with the corporate form set aside (as the legal entity screens compare); the one
//! record found binds silently, a draft or one without a certificate included. A name or a
//! number several records share, or one a closed legal entity bears, is still asked about.
//!
//! A new record's id is derived from the run and its place, so the dry run and the apply
//! plan the same ids. A department is new within its own workplace (and so its own legal
//! entity): the same team name in two legal entities is two teams.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::cells::name_key;
use super::company_review::{SOLE_ENTITY_KEY, company_key, workplace_entity_key};
use super::names::bound_name;
use super::plan::{Decisions, ImportRow, PlanFacts, PlannedRow};
use super::plan_rows::plan_rows;

/// A legal entity of the tenant, certified or not: its current name, the business
/// registration numbers it holds (digits only), whether it is closed, and its open
/// workplaces, the primary first.
#[derive(Debug, Clone)]
pub struct EntityOnFile {
    pub id: Uuid,
    pub name: String,
    pub registration_numbers: Vec<String>,
    pub closed: bool,
    pub workplaces: Vec<Uuid>,
}

/// A legal entity's name as registered names are compared: its corporate form set aside.
pub type NameKey = fn(&str) -> String;

/// A record the apply creates. `opened`: the earliest hire date of the people it takes,
/// so nobody is placed before it exists; `None` when nobody it takes has one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewEntity {
    pub id: Uuid,
    pub name: String,
    pub opened: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewWorkplace {
    pub id: Uuid,
    pub legal_entity_id: Uuid,
    pub name: String,
    pub opened: Option<String>,
}

/// `parent_id`: a department above it (new or on file); `None`: directly in the workplace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewDepartment {
    pub id: Uuid,
    pub workplace_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
}

/// What the apply creates, parents before children.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SetupOrg {
    pub legal_entities: Vec<NewEntity>,
    pub workplaces: Vec<NewWorkplace>,
    pub departments: Vec<NewDepartment>,
}

impl SetupOrg {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.legal_entities.is_empty() && self.workplaces.is_empty() && self.departments.is_empty()
    }
}

/// The maps the planner reads, owned so the new records can join them.
struct Org {
    company_workplaces: BTreeMap<String, Vec<Uuid>>,
    units: BTreeMap<String, Vec<Uuid>>,
    unit_paths: BTreeMap<String, Vec<Uuid>>,
    unit_workplaces: BTreeMap<Uuid, Uuid>,
    workplaces: BTreeMap<String, Vec<Uuid>>,
}

impl Org {
    fn facts<'a>(&'a self, live: &PlanFacts<'a>) -> PlanFacts<'a> {
        PlanFacts {
            company_workplaces: &self.company_workplaces,
            units: &self.units,
            unit_paths: &self.unit_paths,
            unit_workplaces: &self.unit_workplaces,
            workplaces: &self.workplaces,
            ..*live
        }
    }
}

fn stable_id(run: Uuid, kind: &str, key: &str) -> Uuid {
    let digest = Sha256::new()
        .chain_update(run.as_bytes())
        .chain_update(kind.as_bytes())
        .chain_update([0])
        .chain_update(key.as_bytes())
        .finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_custom_bytes(bytes).into_uuid()
}

/// How many of `ids` a name could mean: exactly, else once spaces and case are set aside.
fn named(text: &str, workplaces: &BTreeMap<String, Vec<Uuid>>, ids: &[Uuid]) -> usize {
    let within = |name: &dyn Fn(&str) -> bool| -> BTreeSet<Uuid> {
        (workplaces.iter())
            .filter(|(n, _)| name(n))
            .flat_map(|(_, found)| found.iter().filter(|id| ids.contains(id)).copied())
            .collect()
    };
    let exact = within(&|n| n == text);
    if exact.is_empty() {
        within(&|n| name_key(n) == name_key(text)).len()
    } else {
        exact.len()
    }
}

/// The rows planned in setup: the legal entities, workplaces and departments the file
/// names and the console lacks are planned as new, and the plan is made against them. The
/// returned decisions carry the legal entity each row was bound to, for the review.
#[must_use]
pub fn setup_plan(
    rows: &[ImportRow],
    live: &PlanFacts<'_>,
    decisions: &Decisions,
    (entities, name_key_of): (&[EntityOnFile], NameKey),
    run: Uuid,
) -> (Vec<PlannedRow>, Decisions, SetupOrg) {
    let mut org = Org {
        company_workplaces: live.company_workplaces.clone(),
        units: live.units.clone(),
        unit_paths: live.unit_paths.clone(),
        unit_workplaces: live.unit_workplaces.clone(),
        workplaces: live.workplaces.clone(),
    };
    // A row naming no legal entity is read within the one its workplace belongs to.
    for entity in entities.iter().filter(|e| !e.closed) {
        for at in &entity.workplaces {
            (org.company_workplaces)
                .entry(workplace_entity_key(*at))
                .or_insert_with(|| entity.workplaces.clone());
        }
    }
    let mut answers = decisions.clone();
    let mut setup = SetupOrg::default();
    let file = Entities {
        on_file: entities,
        key: name_key_of,
        run,
    };
    bind_entities(rows, &file, &mut org, &mut answers, &mut setup);
    // A row naming no legal entity is not put in the one on file while another is created.
    if !setup.legal_entities.is_empty() {
        org.company_workplaces.remove(SOLE_ENTITY_KEY);
    }
    let first = plan_rows(rows, &org.facts(live), &answers);
    add_departments(&first, run, &mut org, &mut setup);
    let plan = plan_rows(rows, &org.facts(live), &answers);
    prune(&mut setup, &plan);
    (plan, answers, setup)
}

/// The legal entities on file and how their names compare.
struct Entities<'a> {
    on_file: &'a [EntityOnFile],
    key: NameKey,
    run: Uuid,
}

/// How a row names its legal entity: by number when it gives one, else by name.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Named {
    Number(String),
    Name(String),
}

impl Entities<'_> {
    fn named(&self, row: &ImportRow) -> Option<Named> {
        let digits: String = (row.company_brn.as_deref().unwrap_or_default().chars())
            .filter(char::is_ascii_digit)
            .collect();
        let name = row.company.trim();
        if !digits.is_empty() {
            Some(Named::Number(digits))
        } else if name.is_empty() {
            None
        } else {
            Some(Named::Name((self.key)(name)))
        }
    }

    /// The legal entity `named` binds: the one on file, else a new one when nothing on file
    /// could be it; `None` when the operator is asked.
    fn bind(&self, named: &Named, name: &str, setup: &mut SetupOrg) -> Option<Uuid> {
        let same_name = |e: &&EntityOnFile| (self.key)(&e.name) == (self.key)(name);
        let found: Vec<&EntityOnFile> = match named {
            Named::Number(digits) => (self.on_file.iter())
                .filter(|e| e.registration_numbers.contains(digits))
                .collect(),
            Named::Name(_) => self.on_file.iter().filter(same_name).collect(),
        };
        match found[..] {
            [one] if !one.closed => return Some(one.id),
            [] => {}
            // Closed, or several share it: the operator says which.
            _ => return None,
        }
        // A number on file under no legal entity is a new one, unless one of the row's name is
        // on file: that one may be it, before its certificate, so it is asked about.
        if name.is_empty() || self.on_file.iter().any(|e| same_name(&e)) {
            return None;
        }
        let identity = match named {
            Named::Number(digits) => format!("number:{digits}"),
            Named::Name(key) => format!("name:{key}"),
        };
        let id = stable_id(self.run, "entity", &identity);
        if !setup.legal_entities.iter().any(|e| e.id == id) {
            (setup.legal_entities).push(NewEntity {
                id,
                name: name.to_owned(),
                opened: None,
            });
        }
        Some(id)
    }
}

/// Each legal entity a row names: the one on file, else a new one; and the workplace each
/// row names within it, else a new one there.
fn bind_entities(
    rows: &[ImportRow],
    file: &Entities<'_>,
    org: &mut Org,
    answers: &mut Decisions,
    setup: &mut SetupOrg,
) {
    // How the legal entity is named → (legal entity, its workplaces, primary first).
    let mut bound = BTreeMap::<Named, (Uuid, Vec<Uuid>)>::new();
    let mut keys = BTreeMap::<String, Named>::new();
    for row in rows {
        let key = company_key(row);
        let Some(naming) = file.named(row) else {
            continue;
        };
        if answers.company_map.contains_key(&key) {
            continue;
        }
        if !bound.contains_key(&naming) {
            let Some(id) = file.bind(&naming, row.company.trim(), setup) else {
                continue;
            };
            let places = (file.on_file.iter().find(|e| e.id == id))
                .map(|e| e.workplaces.clone())
                .or_else(|| (bound.values().find(|(e, _)| *e == id)).map(|(_, p)| p.clone()))
                .unwrap_or_default();
            bound.insert(naming.clone(), (id, places));
        }
        keys.insert(key.clone(), naming.clone());
        let Some(text) = row.workplace.as_deref().map(str::trim) else {
            continue;
        };
        let (entity, places) = bound.get(&naming).cloned().unwrap_or_default();
        if bound_name(text, &scoped(&org.workplaces, &places)).is_some()
            || named(text, &org.workplaces, &places) > 0
        {
            continue;
        }
        let id = stable_id(
            file.run,
            "workplace",
            &format!("{entity}\0{}", name_key(text)),
        );
        new_workplace(setup, org, (id, entity, text));
        // Every company key naming this legal entity sees the new workplace.
        for (_, places) in bound.values_mut().filter(|(e, _)| *e == entity) {
            places.push(id);
        }
    }
    for row in rows {
        let key = company_key(row);
        let Some((entity, places)) = keys.get(&key).and_then(|naming| bound.get_mut(naming)) else {
            continue;
        };
        // A legal entity nobody names a workplace of gets one, under its own name.
        if places.is_empty() {
            let id = stable_id(file.run, "workplace", &format!("{entity}\0"));
            new_workplace(setup, org, (id, *entity, row.company.trim()));
            places.push(id);
        }
        answers
            .company_map
            .insert(key.clone(), places.first().copied());
        org.company_workplaces.insert(key, places.clone());
    }
}

fn new_workplace(setup: &mut SetupOrg, org: &mut Org, (id, entity, name): (Uuid, Uuid, &str)) {
    if setup.workplaces.iter().any(|w| w.id == id) {
        return;
    }
    setup.workplaces.push(NewWorkplace {
        id,
        legal_entity_id: entity,
        name: name.to_owned(),
        opened: None,
    });
    org.workplaces.entry(name.to_owned()).or_default().push(id);
}

fn scoped(workplaces: &BTreeMap<String, Vec<Uuid>>, ids: &[Uuid]) -> BTreeMap<String, Vec<Uuid>> {
    (workplaces.iter())
        .map(|(name, found)| {
            let found: Vec<Uuid> = found
                .iter()
                .filter(|id| ids.contains(id))
                .copied()
                .collect();
            (name.clone(), found)
        })
        .filter(|(_, found)| !found.is_empty())
        .collect()
}

/// A department a placed person names that their workplace lacks, created there with the
/// departments above it the cell names.
fn add_departments(plan: &[PlannedRow], run: Uuid, org: &mut Org, setup: &mut SetupOrg) {
    let unknown = (plan.iter().filter_map(|row| row.new_person.as_ref()))
        .filter(|person| person.unplaced_reason == Some("unit_unknown"));
    for person in unknown {
        let (Some(at), path) = (person.workplace_id, &person.org_unit_path) else {
            continue;
        };
        let mut parent: Option<Uuid> = None;
        for (depth, name) in path.iter().enumerate() {
            let key = path[..=depth].join(" > ");
            let id = stable_id(run, "department", &format!("{at}\0{key}"));
            if setup.departments.iter().any(|d| d.id == id) {
                parent = Some(id);
                continue;
            }
            // A department above the new one that the workplace already has is used as it is.
            if depth + 1 < path.len() {
                let here: Vec<Uuid> = (org.units.get(name).into_iter().flatten())
                    .filter(|unit| org.unit_workplaces.get(unit) == Some(&at))
                    .copied()
                    .collect();
                match here[..] {
                    [one] => {
                        parent = Some(one);
                        continue;
                    }
                    [] => {}
                    _ => break,
                }
            }
            setup.departments.push(NewDepartment {
                id,
                workplace_id: at,
                parent_id: parent,
                name: name.clone(),
            });
            org.units.entry(name.clone()).or_default().push(id);
            org.unit_workplaces.insert(id, at);
            if depth > 0 {
                org.unit_paths.entry(key).or_default().push(id);
            }
            parent = Some(id);
        }
    }
}

/// Only what a planned person lands in (and what holds it) is created, each dated from the
/// earliest hire it takes.
fn prune(setup: &mut SetupOrg, plan: &[PlannedRow]) {
    let people: Vec<_> = plan
        .iter()
        .filter_map(|row| row.new_person.as_ref())
        .collect();
    let mut units: BTreeSet<Uuid> = people.iter().filter_map(|p| p.org_unit_id).collect();
    for department in setup.departments.iter().rev() {
        if units.contains(&department.id)
            && let Some(parent) = department.parent_id
        {
            units.insert(parent);
        }
    }
    setup.departments.retain(|d| units.contains(&d.id));
    let earliest = |at: Uuid| {
        (people.iter())
            .filter(|p| p.workplace_id == Some(at))
            .filter_map(|p| p.hire_date.clone())
            .min()
    };
    let held: BTreeSet<Uuid> = setup.departments.iter().map(|d| d.workplace_id).collect();
    setup
        .workplaces
        .retain(|w| held.contains(&w.id) || people.iter().any(|p| p.workplace_id == Some(w.id)));
    for workplace in &mut setup.workplaces {
        workplace.opened = earliest(workplace.id);
    }
    let workplaces = setup.workplaces.clone();
    setup
        .legal_entities
        .retain(|e| workplaces.iter().any(|w| w.legal_entity_id == e.id));
    for entity in &mut setup.legal_entities {
        entity.opened = (workplaces.iter())
            .filter(|w| w.legal_entity_id == entity.id)
            .filter_map(|w| w.opened.clone())
            .min();
    }
}

#[cfg(test)]
#[path = "setup_org_tests.rs"]
mod tests;
