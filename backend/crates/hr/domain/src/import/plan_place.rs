//! MR-7: what an imported row records beyond the person itself: the unit
//! (or unplaced), the workplace the person is placed at, and the employment
//! type of the employment profile. Never a refusal for a value nobody
//! answered: the field stays empty and the plan row says why.

use uuid::Uuid;

use super::unit_path::unit_ids;

use super::normalize::employment_type_code;
use super::plan::{Decisions, Deferred, ImportRow, PlanFacts};

/// The unit a current person is bound to, and the file's unit name when it
/// resolves to none (the operator's "unplaced", an unknown or an ambiguous
/// name).
pub(super) fn unit(
    name: Option<&String>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> (Option<Uuid>, Option<String>) {
    let Some(name) = name else {
        return (None, None);
    };
    let id = match decisions.unit_map.get(name) {
        Some(answer) => *answer,
        None => unit_ids(name, facts).and_then(|ids| (ids.len() == 1).then(|| ids[0])),
    };
    (id, id.is_none().then(|| name.clone()))
}

/// The department named `name` in workplace `at` only: the operator's answer
/// when it is a department there (or leaves it unplaced), else the one
/// department of that name there. A name only another workplace has is a
/// department to create here, never a move to that workplace.
fn unit_at(
    name: Option<&String>,
    at: Uuid,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> (Option<Uuid>, Option<String>) {
    let Some(name) = name else {
        return (None, None);
    };
    let here = |id: &Uuid| facts.unit_workplaces.get(id) == Some(&at);
    let id = match decisions.unit_map.get(name) {
        Some(None) => None,
        Some(Some(answer)) if here(answer) => Some(*answer),
        _ => unit_ids(name, facts).and_then(|ids| {
            let mut found = ids.iter().filter(|id| here(id));
            match (found.next(), found.next()) {
                (Some(id), None) => Some(*id),
                _ => None,
            }
        }),
    };
    (id, id.is_none().then(|| name.clone()))
}

/// The workplace of a current person: the one the unit sits in, else the one
/// the workplace text names (the operator's answer, else the one open
/// workplace of that exact name). `Err` when the two disagree; the second
/// value is the text when it named no workplace.
pub(super) fn workplace(
    unit: Option<Uuid>,
    text: Option<&String>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Result<(Option<Uuid>, Option<String>), ()> {
    let at_unit = unit.and_then(|unit| facts.unit_workplaces.get(&unit).copied());
    let named = text.and_then(|value| match decisions.workplace_map.get(value) {
        Some(answer) => *answer,
        None => super::names::bound_name(value, facts.workplaces),
    });
    if let (Some(a), Some(b)) = (at_unit, named)
        && a != b
    {
        return Err(());
    }
    let unnamed = text
        .filter(|value| named.is_none() && !decisions.workplace_map.contains_key(*value))
        .cloned();
    Ok((at_unit.or(named), unnamed))
}

/// A current person's place: the department (if it binds), the workplace and
/// the workplace text that bound none; `Err` when the department's workplace
/// is not the named workplace and no group answer says which one wins
/// (r3:hire-19).
pub(super) fn current_place(
    row: &ImportRow,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Result<Place, ()> {
    let key = super::company_review::company_key(row);
    let company = decisions.company_map.get(&key).copied().flatten();
    if awaits_employer(row, decisions) {
        return Ok(Place {
            unit: None,
            unresolved: row.org_unit.clone(),
            workplace: None,
            named: row.workplace.clone(),
            left: false,
        });
    }
    let text = row.workplace.as_ref();
    let company_places = facts.company_workplaces.get(&key);
    // Only a labelled workplace is the sheet's one place; an entity labelled alone places as a column does.
    let file_place = row.file_place && text.is_some();
    // A labelled workplace is the entity's own only; a column's name is the entity's own first.
    let theirs = entity_workplaces(row, facts, decisions, !file_place);
    let scoped = theirs.as_ref().map(|workplaces| PlanFacts {
        workplaces,
        ..*facts
    });
    let scoped = scoped.as_ref().unwrap_or(facts);
    let place = if file_place {
        let (at, named) = workplace(None, text, scoped, decisions)?;
        let (unit, unresolved) = match at {
            Some(at) => unit_at(row.org_unit.as_ref(), at, facts, decisions),
            None => (None, row.org_unit.clone()),
        };
        Place {
            unit,
            unresolved,
            workplace: at,
            named,
            left: false,
        }
    } else {
        let at = workplace(None, text, scoped, decisions).map_or(None, |(at, _)| at);
        let (unit, unresolved) = match &row.org_unit {
            None => (None, None),
            Some(name) => match (
                decisions.unit_map.get(name),
                &in_scope(row, at, facts, decisions)[..],
            ) {
                // The one department of the row's entity is certain; an answer, given
                // for the cell's text, settles only the rows it was asked for.
                (_, [id]) => (Some(*id), None),
                (Some(answer), _) => (*answer, answer.is_none().then(|| name.clone())),
                (None, _) => (None, Some(name.clone())),
            },
        };
        placed(row, unit, unresolved, company, scoped, decisions)?
    };
    if company.is_some()
        && place
            .workplace
            .is_some_and(|w| company_places.is_none_or(|places| !places.contains(&w)))
    {
        return Err(());
    }
    Ok(place)
}

/// The departments a row's cell may mean. A name or path never reaches across legal
/// entities: with the row's entity confirmed, only those placed in its workplaces (or
/// placed nowhere, so in no entity) count. Of those, the ones at the row's workplace
/// `at`, when any are there.
pub(super) fn in_scope(
    row: &ImportRow,
    at: Option<Uuid>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Vec<Uuid> {
    let key = super::company_review::company_key(row);
    let entity = (decisions.company_map.get(&key).copied().flatten()).map(|_| {
        facts
            .company_workplaces
            .get(&key)
            .map_or(&[][..], Vec::as_slice)
    });
    let ids = row
        .org_unit
        .as_deref()
        .and_then(|name| unit_ids(name, facts));
    let place = |id: &Uuid| facts.unit_workplaces.get(id);
    let ours: Vec<Uuid> = (ids.map_or(&[][..], Vec::as_slice).iter())
        .filter(|id| entity.is_none_or(|places| place(id).is_none_or(|w| places.contains(w))))
        .copied()
        .collect();
    let here: Vec<Uuid> = (ours.iter())
        .filter(|id| at.is_some() && place(id) == at.as_ref())
        .copied()
        .collect();
    if here.is_empty() { ours } else { here }
}

/// A row naming an employer that is not confirmed: nothing in it is placed until it is.
pub(super) fn awaits_employer(row: &ImportRow, decisions: &Decisions) -> bool {
    let key = super::company_review::company_key(row);
    (!row.company.is_empty() || row.company_brn.is_some())
        && decisions.company_map.get(&key).copied().flatten().is_none()
}

/// The workplace names a row is read against once its legal entity is confirmed: a name
/// the entity has names only its own workplace; with `others`, any other name stays
/// tenant-wide (a place only another entity has is then the conflict question, never
/// that place), else it is left out. `None` without a confirmed entity.
pub(super) fn entity_workplaces(
    row: &ImportRow,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
    others: bool,
) -> Option<std::collections::BTreeMap<String, Vec<Uuid>>> {
    let key = super::company_review::company_key(row);
    decisions.company_map.get(&key).copied().flatten()?;
    let places = facts.company_workplaces.get(&key)?;
    let read = facts.workplaces.iter().filter_map(|(name, ids)| {
        let theirs: Vec<Uuid> = ids
            .iter()
            .filter(|id| places.contains(id))
            .copied()
            .collect();
        let ids = if theirs.is_empty() {
            others.then(|| ids.clone())?
        } else {
            theirs
        };
        Some((name.clone(), ids))
    });
    Some(read.collect())
}

/// [`current_place`] of a row that names its own place: the department's
/// workplace, else the named one; `Err` on a conflict no group answer settles.
fn placed(
    row: &ImportRow,
    unit: Option<Uuid>,
    unresolved: Option<String>,
    company: Option<Uuid>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Result<Place, ()> {
    let text = row.workplace.as_ref();
    Ok(match workplace(unit, text, facts, decisions) {
        Ok((at, named)) => Place {
            unit,
            unresolved,
            workplace: at.or(company.filter(|_| row.org_unit.is_none() && text.is_none())),
            named,
            left: false,
        },
        Err(()) => match decisions
            .group_answers
            .get("workplace_conflict")
            .map(String::as_str)
        {
            Some("follow_unit") => {
                let at = unit.and_then(|u| facts.unit_workplaces.get(&u).copied());
                Place {
                    unit,
                    unresolved,
                    workplace: at,
                    named: None,
                    left: false,
                }
            }
            Some("follow_workplace") => {
                let (at, named) = workplace(None, text, facts, decisions)?;
                Place {
                    unit: None,
                    unresolved: row.org_unit.clone(),
                    workplace: at,
                    named,
                    left: true,
                }
            }
            _ => return Err(()),
        },
    })
}

/// Where [`current_place`] puts a person; `left`: the department is left
/// unplaced by the operator's group answer.
pub(super) struct Place {
    pub unit: Option<Uuid>,
    pub unresolved: Option<String>,
    pub workplace: Option<Uuid>,
    pub named: Option<String>,
    pub left: bool,
}

/// W03: why a current person comes in unplaced, counted by the dry run. A
/// person with no department text at a workplace is placed (directly under
/// the workplace).
pub(super) fn unplaced_reason(
    row: &ImportRow,
    unit: Option<Uuid>,
    workplace: Option<Uuid>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Option<&'static str> {
    if unit.is_some() {
        return workplace.is_none().then_some("workplace_unknown");
    }
    let Some(name) = &row.org_unit else {
        return workplace.is_none().then_some("no_place");
    };
    // A sheet with one place counts the departments of that workplace only.
    let counted = |id: &&Uuid| {
        !row.file_place || workplace.is_none_or(|w| facts.unit_workplaces.get(*id) == Some(&w))
    };
    Some(match decisions.unit_map.get(name) {
        Some(None) => "unit_left_unplaced",
        _ if in_scope(row, workplace, facts, decisions)
            .iter()
            .filter(counted)
            .count()
            > 1 =>
        {
            "unit_ambiguous"
        }
        _ => "unit_unknown",
    })
}

/// The employment type code of the row: the operator's answer, else the code
/// or a label with one meaning (W02, reported as `auto_mapped`). A label
/// nobody mapped stays empty and comes back deferred (`value_map`), which the
/// review queue makes a blocking question.
pub(super) fn employment_type(
    text: Option<&String>,
    decisions: &Decisions,
) -> (Option<String>, Option<Deferred>) {
    let Some(value) = text else {
        return (None, None);
    };
    if let Some(answer) = decisions.employment_type_map.get(value) {
        return (answer.clone(), None);
    }
    match employment_type_code(value) {
        Some(code) => (Some(code.to_owned()), None),
        None => (
            None,
            Some(Deferred {
                field: "employment_type",
                from: None,
                to: Some(value.clone()),
                route: "value_map",
            }),
        ),
    }
}
