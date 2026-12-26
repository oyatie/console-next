// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether the workplace and department texts of a row still mean the places a person on file
//! is at. Somebody at a place that bears the text is where it says, whichever of two such places
//! the text was answered to mean. Else what it means today goes first: this run's answer, or the
//! place that bears the name. What an earlier import was answered, and what the place was called
//! before, count only while no place bears it. A text that an earlier file left on the unplaced
//! list is no change either, also once somebody was placed by hand, until a place bears it: one
//! place or several, theirs or another one's.

use std::collections::BTreeMap;

use uuid::Uuid;

use super::company_review::{company_key, workplace_entity_key};
use super::names::{answer_key, bound_name, org_name_key};
use super::plan::{Decisions, ImportRow, OnFile, PlanFacts};
use super::plan_place::{named_workplace, namesakes};

/// `named`: the text is the name of the place `on_file`; `borne`: some place bears it; `once`:
/// it meant the place before, by an earlier answer or as its earlier name; `waited`: [`waits`].
fn means(
    on_file: Uuid,
    (named, borne): (bool, bool),
    answer: Option<&Option<Uuid>>,
    (once, waited): (bool, bool),
) -> bool {
    named
        || match answer {
            Some(Some(id)) => *id == on_file,
            Some(None) => !borne && waited,
            None => !borne && (once || waited),
        }
}

/// Whether the text an earlier file left on the unplaced list (`left`) still says nothing new:
/// this run's answer is "no place here", or there is none and nothing bears the text.
fn waits(
    left: Option<&String>,
    text: &str,
    answer: Option<&Option<Uuid>>,
    borne: impl Fn() -> bool,
) -> bool {
    left.is_some_and(|left| left == text) && answer.map_or_else(|| !borne(), Option::is_none)
}

/// The workplaces of the person's own legal entity, those this run plans for it among them.
fn own_places<'a>(row: &ImportRow, at: Uuid, facts: &PlanFacts<'a>) -> Option<&'a Vec<Uuid>> {
    (facts.company_workplaces.get(&company_key(row)))
        .or_else(|| facts.company_workplaces.get(&workplace_entity_key(at)))
}

fn workplace_name<'a>(at: Option<Uuid>, facts: &PlanFacts<'a>) -> Option<&'a String> {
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
    let answer = (decisions.workplace_map).get(&answer_key(row, text, false));
    // Two places of one name bear it as one does: a new person's row is asked which it means.
    let is_text = |name: &String| org_name_key(name) == org_name_key(text);
    let left = person.unresolved_workplace.as_ref();
    let waited = waits(left, text, answer, || facts.workplaces.keys().any(is_text));
    let Some(at) = person.workplace_id else {
        return waited;
    };
    let spelled = workplace_name(Some(at), facts)
        .is_some_and(|here| org_name_key(here) == org_name_key(text));
    if entity_moves {
        return spelled;
    }
    let own = own_places(row, at, facts);
    let theirs = |id: &&Uuid| own.is_none_or(|own| own.contains(id));
    let workplaces: BTreeMap<String, Vec<Uuid>> = (facts.workplaces.iter())
        .map(|(name, ids)| (name.clone(), ids.iter().filter(theirs).copied().collect()))
        .filter(|(_, ids): &(String, Vec<Uuid>)| !ids.is_empty())
        .collect();
    let bound = bound_name(text, &workplaces);
    means(
        at,
        (
            bound.map_or(spelled, |id| id == at),
            workplaces.keys().any(is_text),
        ),
        answer,
        (
            row.chosen_workplace == Some(at) || person.workplace_names.iter().any(is_text),
            waited,
        ),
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
    let answer = (decisions.unit_map).get(&answer_key(row, text, true));
    // Compared by legal entity and full path.
    let any = namesakes(row, text, (None, false), facts, decisions);
    let waited = !entity_moves
        && waits(person.unresolved_org_unit.as_ref(), text, answer, || {
            !any.is_empty() || named_workplace(row, facts, decisions).is_some()
        });
    let Some(on_file) = person.org_unit_id.filter(|_| !entity_moves) else {
        return spelled || waited;
    };
    // On a row that names a workplace, a department only another workplace has is not what the
    // text means at theirs.
    let at = person.workplace_id.filter(|_| row.workplace.is_some());
    let borne = any.iter().any(|id| {
        at.is_none() || (facts.unit_workplaces.get(id)).is_none_or(|sits| Some(*sits) == at)
    });
    means(
        on_file,
        (spelled || any.contains(&on_file), borne),
        answer,
        // shortcut: an older path is known by its earlier names only when it is the name alone.
        (
            row.chosen_unit == Some(on_file) || person.unit_names.iter().any(|name| name == text),
            waited,
        ),
    )
}

/// The change of a place: what is on file, what the row says, and whether that is a place of
/// another legal entity, which no order crosses.
pub(super) type Sides = (Option<String>, Option<String>, bool);

/// `from` and `to`, each under its legal entity when the place the row means (`at`: its workplace)
/// is another entity's, for places of two entities may bear one name. A row that names the other
/// entity says so on a line of its own.
fn sides(
    row: &ImportRow,
    (from, to): (Option<&String>, &str),
    at: Option<Uuid>,
    (person, entity_moves): (&OnFile, bool),
    facts: &PlanFacts<'_>,
) -> Sides {
    let across = || {
        let here = person.workplace_id.filter(|_| !entity_moves)?;
        let own = own_places(row, here, facts)?;
        Some((here, at.filter(|at| !own.contains(at))?))
    };
    let Some((here, there)) = across() else {
        return (from.cloned(), Some(to.to_owned()), false);
    };
    let under = |at: Uuid, place: Option<&str>| {
        let entity = facts.entity_names.get(&at).map(String::as_str);
        let parts: Vec<&str> = entity.into_iter().chain(place).collect();
        (!parts.is_empty()).then(|| parts.join(" > "))
    };
    let from = under(here, from.map(String::as_str));
    (from, under(there, Some(to)), true)
}

/// The department on file and the one the row's text means.
pub(super) fn unit_sides(
    row: &ImportRow,
    text: &str,
    on_file: (&OnFile, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Sides {
    let answer = decisions.unit_map.get(&answer_key(row, text, true));
    let unit = answer.copied().unwrap_or_else(|| {
        match namesakes(row, text, (None, false), facts, decisions)[..] {
            [only] => Some(only),
            _ => None,
        }
    });
    let at = unit.and_then(|unit| facts.unit_workplaces.get(&unit).copied());
    sides(row, (on_file.0.org_unit.as_ref(), text), at, on_file, facts)
}

/// The workplace on file and the one the row's text means.
pub(super) fn workplace_sides(
    row: &ImportRow,
    text: &str,
    on_file: (&OnFile, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Sides {
    let answer = decisions.workplace_map.get(&answer_key(row, text, false));
    let at = (answer.copied()).unwrap_or_else(|| bound_name(text, facts.workplaces));
    let from = workplace_name(on_file.0.workplace_id, facts);
    sides(row, (from, text), at, on_file, facts)
}
