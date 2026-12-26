// SPDX-License-Identifier: LicenseRef-Proprietary
//! The first place of a person on file nobody had placed: the legal entity, workplace and
//! department a later sheet fills in are written as a new person's are. A place already
//! recorded, or one that does not read to a single workplace, is not touched here.

use super::plan::{
    Decisions, ENTITY_UNDECIDED, FieldChange, FirstPlace, ImportRow, OnFile, PlanFacts, PlannedRow,
};
use super::plan_place::{current_place, unplaced_reason};
use super::unit_path::{unit_name, unit_path};

/// The place and the changes that show it; `None`: whatever the row names is held.
pub(super) fn first_place(
    row: &ImportRow,
    person: &OnFile,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Option<(FirstPlace, Vec<FieldChange>)> {
    let first_entity = person.company == ENTITY_UNDECIDED;
    let names_one = !row.company.is_empty()
        || row.company_brn.is_some()
        || row.workplace.is_some()
        || row.org_unit.is_some();
    if person.workplace_id.is_some()
        || person.assigned
        || person.status == "EXITED"
        || !names_one
        || !first_entity && row.company != person.company
    {
        return None;
    }
    let at = current_place(row, facts, decisions).ok()?;
    let workplace_id = at.workplace.filter(|_| at.named.is_none())?;
    // A department they are in already stays, and says where they are.
    let own = person.org_unit_id;
    let elsewhere = own.and_then(|unit| facts.unit_workplaces.get(&unit));
    if elsewhere.is_some_and(|at| *at != workplace_id) {
        return None;
    }
    let org_unit_id = at.unit.filter(|_| own.is_none());
    let org_unit = (row.org_unit.as_deref())
        .filter(|_| org_unit_id.is_some())
        .map(|text| unit_name(text, facts.units).to_owned());
    let unresolved = at.unresolved.filter(|_| own.is_none());
    let workplace = (facts.workplaces.iter())
        .find(|(_, ids)| ids.contains(&workplace_id))
        .map(|(name, _)| name.clone());
    let recorded = (!first_entity).then(|| person.company.clone());
    let company = Some(row.company.clone()).filter(|c| !c.is_empty() && first_entity);
    let changes = [
        ("company", recorded, company),
        ("workplace", None, workplace),
        ("org_unit", person.org_unit.clone(), org_unit.clone()),
    ];
    let place = FirstPlace {
        workplace_id,
        hire_date: person.period_starts.last().map(ToString::to_string),
        unplaced_reason: (unresolved.is_some())
            .then(|| unplaced_reason(row, None, Some(workplace_id), facts, decisions))
            .flatten(),
        org_unit_id,
        org_unit,
        org_unit_path: (unresolved.iter())
            .flat_map(|text| unit_path(text, facts.units))
            .collect(),
        unresolved_org_unit: unresolved,
        first_entity,
        org_unit_id_before: own,
        unresolved_before: person.unresolved_org_unit.clone(),
    };
    let changes = changes.into_iter().filter_map(|(field, from, to)| {
        Some(FieldChange {
            field,
            from,
            to: to?,
        })
    });
    Some((place, changes.collect()))
}

/// Where a row puts its person: a new one, or one on file nobody had placed.
pub(super) struct Lands<'a> {
    pub workplace: Option<uuid::Uuid>,
    pub unit: Option<uuid::Uuid>,
    pub path: &'a [String],
    pub hire: Option<&'a String>,
    /// The department the cell names is not known there.
    pub unknown: bool,
}

pub(super) fn lands(plan: &PlannedRow) -> Option<Lands<'_>> {
    let new = plan.new_person.as_ref().map(|p| Lands {
        workplace: p.workplace_id,
        unit: p.org_unit_id,
        path: &p.org_unit_path,
        hire: p.hire_date.as_ref(),
        unknown: p.unplaced_reason == Some("unit_unknown"),
    });
    let first = || {
        plan.first_place.as_ref().map(|p| Lands {
            workplace: Some(p.workplace_id),
            unit: p.org_unit_id,
            path: &p.org_unit_path,
            hire: p.hire_date.as_ref(),
            unknown: p.unplaced_reason == Some("unit_unknown"),
        })
    };
    new.or_else(first)
}
