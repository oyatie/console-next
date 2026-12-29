// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether a row's workplace or department text says something new about a person on file.
//!
//! The text is read as an import of the row would read it today: in the row's own legal entity and
//! workplace, with this run's answers. A place that is theirs says nothing new, nor does one of
//! several that is; another place, or several others, is named. A text that means no place is
//! named too, unless it waits already on the unplaced list, where an earlier file left it. A text
//! that no place bears today still means what an earlier import was answered, or the place that
//! bore it before.

use uuid::Uuid;

use super::company_review::{company_key, workplace_entity_key};
use super::names::{answer_key, bound_name, org_name_key};
use super::plan::{Decisions, ImportRow, OnFile, PlanFacts};
use super::plan_place::{named_workplace, namesakes};

/// The one rule for both texts. `here`: the person's place; `meant`: the places the text means
/// today; `waits`: an earlier file left the text on the unplaced list.
fn nothing_new(here: Option<Uuid>, meant: &[Uuid], waits: bool) -> bool {
    match meant {
        [] => waits,
        _ => here.is_some_and(|here| meant.contains(&here)),
    }
}

/// The workplaces of the person's own legal entity, those this run plans for it among them.
fn own_places<'a>(
    row: &ImportRow,
    at: Option<Uuid>,
    facts: &PlanFacts<'a>,
) -> Option<&'a Vec<Uuid>> {
    (facts.company_workplaces.get(&company_key(row)))
        .or_else(|| facts.company_workplaces.get(&workplace_entity_key(at?)))
}

fn workplace_name<'a>(at: Option<Uuid>, facts: &PlanFacts<'a>) -> Option<&'a String> {
    let at = at?;
    (facts.workplaces.iter())
        .find(|(_, ids)| ids.contains(&at))
        .map(|(name, _)| name)
}

/// The workplaces the row's text means today: those of the person's legal entity that bear it, else
/// theirs by an earlier answer or name, else any other entity's. This run's answer goes before all
/// of them, save that the name of their own workplace always means it.
fn workplaces_meant(
    row: &ImportRow,
    text: &str,
    person: &OnFile,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Vec<Uuid> {
    let here = person.workplace_id;
    let own = own_places(row, here, facts);
    let is_text = |name: &String| org_name_key(name) == org_name_key(text);
    let bearing = |anyone: bool| {
        let ids = |exact: bool| -> Vec<Uuid> {
            (facts.workplaces.iter())
                .filter(|(name, _)| if exact { *name == text } else { is_text(name) })
                .flat_map(|(_, ids)| ids)
                .filter(|id| anyone || own.is_none_or(|own| own.contains(id)))
                .copied()
                .collect()
        };
        let exact = ids(true);
        if exact.is_empty() { ids(false) } else { exact }
    };
    let theirs = bearing(false);
    if here.is_some_and(|here| theirs.contains(&here)) {
        return theirs;
    }
    if let Some(answer) = decisions.workplace_map.get(&answer_key(row, text, false)) {
        return Vec::from_iter(*answer);
    }
    if !theirs.is_empty() {
        return theirs;
    }
    match here {
        Some(at) if row.chosen_workplace == here || person.workplace_names.iter().any(is_text) => {
            vec![at]
        }
        _ => bearing(true),
    }
}

/// Whether the row's workplace text says nothing new about `person`. `entity_moves`: the row names
/// another legal entity, so only the names are compared.
pub(super) fn same_workplace(
    row: &ImportRow,
    text: &str,
    (person, entity_moves): (&OnFile, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> bool {
    if entity_moves {
        return workplace_name(person.workplace_id, facts)
            .is_some_and(|here| org_name_key(here) == org_name_key(text));
    }
    nothing_new(
        person.workplace_id,
        &workplaces_meant(row, text, person, facts, decisions),
        person.unresolved_workplace.as_deref() == Some(text),
    )
}

/// Whether the row's department text says nothing new about `person`. It means a department of the
/// workplace the row names, or of theirs: one of the name elsewhere is another team. On a row
/// that names no known workplace it means any of the legal entity's.
pub(super) fn same_unit(
    row: &ImportRow,
    text: &str,
    (person, entity_moves): (&OnFile, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> bool {
    let here = person.org_unit_id;
    let any = namesakes(row, text, (None, false), facts, decisions);
    let named = person.org_unit.as_deref() == Some(text);
    if entity_moves {
        return named;
    }
    // Whichever of its namesakes a new person's row was answered to mean.
    if named || here.is_some_and(|here| any.contains(&here)) {
        return true;
    }
    let at = (row.workplace.as_ref())
        .map(|text| workplaces_meant(row, text, person, facts, decisions))
        .and_then(|meant| <[Uuid; 1]>::try_from(meant).ok())
        .map(|[at]| at);
    let there = |id: &Uuid| {
        let sits = facts.unit_workplaces.get(id).copied();
        at.is_none() || sits.is_none() || sits == at || sits == person.workplace_id
    };
    let mut meant: Vec<Uuid> = any.into_iter().filter(there).collect();
    if let Some(answer) = decisions.unit_map.get(&answer_key(row, text, true)) {
        meant = Vec::from_iter(*answer);
    } else if meant.is_empty()
        // shortcut: an older path is known by its earlier names only when it is the name alone.
        && (row.chosen_unit == here || person.unit_names.iter().any(|name| name == text))
    {
        meant = Vec::from_iter(here);
    }
    // A cell that names a workplace, and no department, means that workplace.
    let waits = person.unresolved_org_unit.as_deref() == Some(text)
        && (at.is_some() || named_workplace(row, facts, decisions).is_none());
    nothing_new(here, &meant, waits)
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
        let own = own_places(row, Some(here), facts)?;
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
