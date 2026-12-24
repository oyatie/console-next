// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether the workplace and department texts of a row still mean the places a person on file
//! is at. What a text means today goes first: this run's answer, else the place that bears the
//! name. What an earlier import was answered, and what the place was called before, count only
//! while no place bears it.

use std::collections::BTreeMap;

use uuid::Uuid;

use super::company_review::{company_key, workplace_entity_key};
use super::names::{answer_key, bound_name, org_name_key};
use super::plan::{Decisions, ImportRow, OnFile, PlanFacts};
use super::plan_place::namesakes;

/// `named`: the text is the name of the place `on_file`; `borne`: some place bears it; `once`:
/// it meant the place before, by an earlier answer or as its earlier name.
fn means(
    on_file: Uuid,
    (named, borne): (bool, bool),
    answer: Option<&Option<Uuid>>,
    once: bool,
) -> bool {
    match answer {
        Some(Some(id)) => *id == on_file,
        Some(None) => named,
        None => named || !borne && once,
    }
}

pub(super) fn workplace_name<'a>(at: Option<Uuid>, facts: &PlanFacts<'a>) -> Option<&'a String> {
    let at = at?;
    (facts.workplaces.iter())
        .find(|(_, ids)| ids.contains(&at))
        .map(|(name, _)| name)
}

/// Whether the row's workplace text means the workplace `person` is at. `entity_moves`: the row
/// names another legal entity, so only the names are compared.
pub(super) fn same_workplace(
    row: &ImportRow,
    text: &str,
    (person, entity_moves): (&OnFile, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> bool {
    let Some(at) = person.workplace_id else {
        return false;
    };
    let spelled = workplace_name(Some(at), facts)
        .is_some_and(|here| org_name_key(here) == org_name_key(text));
    if entity_moves {
        return spelled;
    }
    // Read among the workplaces of the person's own legal entity.
    let own = (facts.company_workplaces.get(&company_key(row)))
        .or_else(|| facts.company_workplaces.get(&workplace_entity_key(at)));
    let theirs = |id: &&Uuid| own.is_none_or(|own| own.contains(id));
    let workplaces: BTreeMap<String, Vec<Uuid>> = (facts.workplaces.iter())
        .map(|(name, ids)| (name.clone(), ids.iter().filter(theirs).copied().collect()))
        .filter(|(_, ids): &(String, Vec<Uuid>)| !ids.is_empty())
        .collect();
    let bound = bound_name(text, &workplaces);
    // Two places of one name bear it as one does: a new person's row is asked which it means.
    let is_text = |name: &String| org_name_key(name) == org_name_key(text);
    means(
        at,
        (
            bound.map_or(spelled, |id| id == at),
            workplaces.keys().any(is_text),
        ),
        (decisions.workplace_map).get(&answer_key(row, text, false)),
        row.chosen_workplace == Some(at) || person.workplace_names.iter().any(is_text),
    )
}

/// Whether the row's department text means the department `person` is in.
pub(super) fn same_unit(
    row: &ImportRow,
    text: &str,
    (person, entity_moves): (&OnFile, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> bool {
    let spelled = person.org_unit.as_deref() == Some(text);
    let Some(on_file) = person.org_unit_id.filter(|_| !entity_moves) else {
        return spelled;
    };
    // Compared by legal entity and full path. On a row that names a workplace, a department only
    // another workplace has is not what the text means at theirs.
    let any = namesakes(row, text, (None, false), facts, decisions);
    let at = person.workplace_id.filter(|_| row.workplace.is_some());
    let borne = any.iter().any(|id| {
        at.is_none() || (facts.unit_workplaces.get(id)).is_none_or(|sits| Some(*sits) == at)
    });
    means(
        on_file,
        (spelled || any.contains(&on_file), borne),
        (decisions.unit_map).get(&answer_key(row, text, true)),
        // shortcut: an older path is known by its earlier names only when it is the name alone.
        row.chosen_unit == Some(on_file) || person.unit_names.iter().any(|name| name == text),
    )
}

/// The department on file and the row's, each under its workplace when both bear one name.
pub(super) fn unit_sides(
    row: &ImportRow,
    text: &str,
    person: &OnFile,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> (Option<String>, String) {
    let answer = (decisions.unit_map.get(&answer_key(row, text, true))).copied();
    let named = |at: Option<Uuid>| {
        workplace_name(at, facts).map_or_else(|| text.to_owned(), |at| format!("{at} > {text}"))
    };
    match answer.flatten() {
        Some(unit) if person.org_unit.as_deref() == Some(text) => (
            Some(named(person.workplace_id)),
            named(facts.unit_workplaces.get(&unit).copied()),
        ),
        _ => (person.org_unit.clone(), text.to_owned()),
    }
}
