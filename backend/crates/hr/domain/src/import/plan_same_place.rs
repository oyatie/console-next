// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether the workplace and department texts of a row still mean the places a person on file
//! is at. What a text means today goes first: this run's answer, else the place that bears the
//! name. What an earlier import was answered counts only while no place bears it.

use std::collections::BTreeMap;

use uuid::Uuid;

use super::company_review::{company_key, workplace_entity_key};
use super::names::{answer_key, bound_name, org_name_key};
use super::plan::{Decisions, ImportRow, OnFile, PlanFacts};
use super::plan_place::namesakes;

/// `named`: the text is the name of the place `on_file`; `borne`: some place bears it.
fn means(
    on_file: Uuid,
    (named, borne): (bool, bool),
    answer: Option<&Option<Uuid>>,
    earlier: Option<Uuid>,
) -> bool {
    match answer {
        Some(Some(id)) => *id == on_file,
        Some(None) => named,
        None => named || !borne && earlier == Some(on_file),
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
    let borne = bound_name(text, &workplaces);
    means(
        at,
        (borne.map_or(spelled, |id| id == at), borne.is_some()),
        (decisions.workplace_map).get(&answer_key(row, text, false)),
        row.chosen_workplace,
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
        row.chosen_unit,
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
