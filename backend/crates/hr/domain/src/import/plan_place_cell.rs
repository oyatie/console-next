// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a row's department cell says beyond a department: the workplace it may name, and why a
//! person comes in unplaced.

use uuid::Uuid;

use super::super::names::answer_key;
use super::super::plan::{Decisions, ImportRow, PlanFacts};
use super::super::plan_employer::entity_places;
use super::super::unit_path::unit_ids;
use super::{entity_workplaces, namesakes, workplace};

/// The departments named `name` placed under no workplace (company-level), read only when the
/// row's legal entity has none of that name under a workplace: a company-level department
/// carries no legal entity here, so the entity's own structure comes first.
pub(super) fn company_level(
    row: &ImportRow,
    name: &str,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Vec<Uuid> {
    let ids = unit_ids(name, facts).map_or(&[][..], Vec::as_slice);
    let places = entity_places(row, facts, decisions);
    let sits = |id: &Uuid| facts.unit_workplaces.get(id);
    let on_file = |id: &&Uuid| {
        !facts
            .planned_units
            .is_some_and(|planned| planned.contains(id))
    };
    if (ids.iter().filter(on_file))
        .any(|id| sits(id).is_some_and(|w| places.is_none_or(|own| own.contains(w))))
    {
        return Vec::new();
    }
    ids.iter()
        .filter(|id| sits(id).is_none())
        .copied()
        .collect()
}

/// The workplace a department cell names when the row's legal entity has no department of
/// that name: one of that entity's workplaces (any, for a row naming no entity) whose name
/// it is, unless the operator answered the cell. For a row whose workplace is that very
/// workplace, only a department of that name sitting there counts.
pub(in crate::import) fn named_workplace(
    row: &ImportRow,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Option<Uuid> {
    let name = row.org_unit.as_ref()?;
    if decisions
        .unit_map
        .contains_key(&answer_key(row, name, true))
    {
        return None;
    }
    let site = match entity_workplaces(row, facts, decisions, false) {
        Some(own) => super::super::names::bound_name(name, &own),
        None => super::super::names::bound_name(name, facts.workplaces),
    }?;
    // The row's own workplace is read among its legal entity's workplaces: another entity's
    // workplace of the same name does not make it ambiguous.
    let theirs = entity_workplaces(row, facts, decisions, true);
    let scoped = theirs.as_ref().map(|workplaces| PlanFacts {
        workplaces,
        ..*facts
    });
    let scoped = scoped.as_ref().unwrap_or(facts);
    let own = facts.setup
        && row.workplace.as_ref().is_some_and(|_| {
            workplace(row, None, scoped, decisions).is_ok_and(|(at, _)| at == Some(site))
        });
    namesakes(row, name, (own.then_some(site), own), facts, decisions)
        .is_empty()
        .then_some(site)
}

/// W03: why a current person comes in unplaced, counted by the dry run. A
/// person with no department text at a workplace is placed (directly under
/// the workplace).
pub(in crate::import) fn unplaced_reason(
    row: &ImportRow,
    unit: Option<Uuid>,
    workplace: Option<Uuid>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Option<&'static str> {
    if unit.is_some() {
        return workplace.is_none().then_some("workplace_unknown");
    }
    if workplace.is_some() && workplace == named_workplace(row, facts, decisions) {
        return None;
    }
    let Some(name) = &row.org_unit else {
        return workplace.is_none().then_some("no_place");
    };
    // A sheet with one place counts the departments of that workplace only, and so does setup,
    // where a name only other workplaces have is a department to create at the row's own.
    let at = (
        workplace,
        (row.file_place || facts.setup) && workplace.is_some(),
    );
    Some(match decisions.unit_map.get(&answer_key(row, name, true)) {
        Some(None) => "unit_left_unplaced",
        _ if namesakes(row, name, at, facts, decisions).len() > 1 => "unit_ambiguous",
        // In setup, two company-level namesakes are asked about, never created again.
        _ if facts.setup && at.1 && company_level(row, name, facts, decisions).len() > 1 => {
            "unit_ambiguous"
        }
        _ => "unit_unknown",
    })
}
