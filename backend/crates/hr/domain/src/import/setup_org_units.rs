// SPDX-License-Identifier: LicenseRef-Proprietary
//! The departments a setup roster names and its workplaces lack, and what of the planned
//! organisation is kept: only what a planned person lands in, and what holds it.

use std::collections::BTreeSet;

use uuid::Uuid;

use sha2::{Digest, Sha256};

use super::{NewDepartment, Org, SetupOrg};
use crate::import::plan::PlannedRow;

/// A department a placed person names that their workplace lacks, created there with the
/// departments above it the cell names.
pub(super) fn add_departments(plan: &[PlannedRow], run: Uuid, org: &mut Org, setup: &mut SetupOrg) {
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
            org.planned.insert(id);
            if depth > 0 {
                org.unit_paths.entry(key).or_default().push(id);
            }
            parent = Some(id);
        }
    }
}

/// Only what a planned person lands in (and what holds it) is created, each dated from the
/// earliest hire it takes.
pub(super) fn prune(setup: &mut SetupOrg, plan: &[PlannedRow]) {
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

/// A planned record's id, stable for one run and key.
pub(super) fn stable_id(run: Uuid, kind: &str, key: &str) -> Uuid {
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
