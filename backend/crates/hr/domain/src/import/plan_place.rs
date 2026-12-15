//! MR-7: what an imported row records beyond the person itself: the unit
//! (or unplaced), the workplace the person is placed at, and the employment
//! type of the employment profile. Never a refusal for a value nobody
//! answered: the field stays empty and the plan row says why.

use uuid::Uuid;

use super::names::answer_key;
use super::plan::{Decisions, ImportRow, PlanFacts};
pub(super) use super::plan_employer::employer;
use super::plan_employer::entity_places;
use super::unit_path::unit_ids;

/// The department a current person is bound to, and the file's department text when it
/// binds none (the operator's "unplaced", an unknown or an ambiguous name). `at`: the
/// workplace the row is read in; with `only_at`, a name only another workplace has is a
/// department to create at `at`, never a move to that workplace.
pub(super) fn unit(
    row: &ImportRow,
    (at, only_at): (Option<Uuid>, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> (Option<Uuid>, Option<String>) {
    let Some(name) = row.org_unit.as_ref() else {
        return (None, None);
    };
    // An answer is applied only within the row's confirmed legal entity (and at `at`, with `only_at`).
    let own = entity_places(row, facts, decisions);
    let fits = |id: &Uuid| {
        let sits = facts.unit_workplaces.get(id);
        (!only_at || sits == at.as_ref())
            && own.is_none_or(|own| sits.is_none_or(|w| own.contains(w)))
    };
    let id = match decisions.unit_map.get(&answer_key(row, name, true)) {
        Some(None) => None,
        Some(Some(answer)) if fits(answer) => Some(*answer),
        _ => match namesakes(row, name, (at, only_at), facts, decisions)[..] {
            [id] => Some(id),
            _ => None,
        },
    };
    (id, id.is_none().then(|| name.clone()))
}

/// The row's department, read within the workplace its text names (if it names one). In
/// setup the file builds the organisation: only that workplace's departments are read, and
/// a name only another workplace has is a department to create at the row's own. A
/// department placed under no workplace (company-level) is no other workplace's: it stays
/// the row's when that workplace has none of the name.
pub(super) fn unit_in_place(
    row: &ImportRow,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> (Option<Uuid>, Option<String>) {
    let at = workplace(row, None, facts, decisions)
        .ok()
        .and_then(|(at, _)| at);
    let strict = facts.setup && at.is_some();
    let read = unit(row, (at, strict), facts, decisions);
    if strict && read.0.is_none() {
        let loose = unit(row, (at, false), facts, decisions);
        if loose
            .0
            .is_some_and(|id| !facts.unit_workplaces.contains_key(&id))
        {
            return loose;
        }
    }
    read
}

/// The departments named `name` a row may mean: those of its confirmed legal entity (any
/// without one; one placed under no workplace only when the entity has none of that name),
/// and of them those in workplace `at` when it has any (only those, with `only_at`).
/// `facts.units` holds no workplace's own unit, so a name never means a workplace. A
/// path means the departments it leads to ([`unit_ids`]).
pub(super) fn namesakes(
    row: &ImportRow,
    name: &str,
    (at, only_at): (Option<Uuid>, bool),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Vec<Uuid> {
    let ids = unit_ids(name, facts).map_or(&[][..], Vec::as_slice);
    let sits = |id: &Uuid| facts.unit_workplaces.get(id);
    let pick = |keep: &dyn Fn(&Uuid) -> bool| ids.iter().copied().filter(|id| keep(id)).collect();
    let mut theirs: Vec<Uuid> = ids.to_vec();
    if let Some(places) = entity_places(row, facts, decisions) {
        theirs = pick(&|id| sits(id).is_some_and(|w| places.contains(w)));
        if theirs.is_empty() {
            theirs = pick(&|id| sits(id).is_none());
        }
    }
    let here: Vec<Uuid> = theirs
        .iter()
        .copied()
        .filter(|id| at.is_some() && sits(id) == at.as_ref())
        .collect();
    if only_at || !here.is_empty() {
        here
    } else {
        theirs
    }
}

/// The workplace of a current person: the one the unit sits in, else the one
/// the workplace text names (the operator's answer when it is one of the row's
/// legal entity's, else the one open workplace of that exact name). `Err` when the two disagree; the second
/// value is the text when it named no workplace.
pub(super) fn workplace(
    row: &ImportRow,
    unit: Option<Uuid>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Result<(Option<Uuid>, Option<String>), ()> {
    let text = row.workplace.as_ref();
    let at_unit = unit.and_then(|unit| facts.unit_workplaces.get(&unit).copied());
    // An answer naming a workplace outside the row's confirmed legal entity is not applied.
    let theirs =
        |id: &Uuid| entity_places(row, facts, decisions).is_none_or(|own| own.contains(id));
    let answer = text
        .and_then(|value| decisions.workplace_map.get(&answer_key(row, value, false)))
        .filter(|answer| answer.as_ref().is_none_or(theirs));
    let named = match answer {
        Some(answer) => *answer,
        None => text.and_then(|value| super::names::bound_name(value, facts.workplaces)),
    };
    if let (Some(a), Some(b)) = (at_unit, named)
        && a != b
    {
        return Err(());
    }
    let unnamed = text
        .filter(|_| named.is_none() && answer.is_none())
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
    let (company, company_places) = employer(row, facts, decisions);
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
    // Only a labelled workplace is the sheet's one place; an entity labelled alone places as a column does.
    let file_place = row.file_place && text.is_some();
    // A labelled workplace is the entity's own only; a column's name is the entity's own first.
    let theirs = entity_workplaces(row, facts, decisions, !file_place);
    let scoped = theirs.as_ref().map(|workplaces| PlanFacts {
        workplaces,
        ..*facts
    });
    let scoped = scoped.as_ref().unwrap_or(facts);
    // A department cell naming the row's own workplace is that workplace (the site level): a
    // department of that name at another workplace (another workplace's rows may plan one) is
    // never read into it.
    let own_site = named_workplace(row, facts, decisions).filter(|site| {
        workplace(row, None, scoped, decisions).is_ok_and(|(at, _)| at == Some(*site))
    });
    let place = if let Some(site) = own_site {
        Place {
            unit: None,
            unresolved: None,
            workplace: Some(site),
            named: None,
            left: false,
        }
    } else if file_place {
        let (at, named) = workplace(row, None, scoped, decisions)?;
        let (unit, unresolved) = match at {
            Some(at) => unit(row, (Some(at), true), facts, decisions),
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
        let (unit, unresolved) = unit_in_place(row, scoped, decisions);
        placed(row, unit, unresolved, company, scoped, decisions)?
    };
    let mut place = place;
    // A department cell naming a workplace (no department of that name): placed there, unasked.
    if place.unit.is_none()
        && !place.left
        && place.named.is_none()
        && let Some(at) = named_workplace(row, facts, decisions)
        && place.workplace.is_none_or(|w| w == at)
    {
        place.unresolved = None;
        place.workplace = Some(at);
    }
    // A legal entity with one workplace places there a row that names no workplace.
    if place.workplace.is_none()
        && text.is_none()
        && let Some([only]) = company_places
            .filter(|_| company.is_some())
            .map(Vec::as_slice)
    {
        place.workplace = Some(*only);
    }
    if company.is_some()
        && place
            .workplace
            .is_some_and(|w| company_places.is_none_or(|places| !places.contains(&w)))
    {
        return Err(());
    }
    Ok(place)
}

/// The workplace a department cell names when the row's legal entity has no department of
/// that name: one of that entity's workplaces (any, for a row naming no entity) whose name
/// it is, unless the operator answered the cell. For a row whose workplace is that very
/// workplace, only a department of that name sitting there counts.
pub(super) fn named_workplace(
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
        Some(own) => super::names::bound_name(name, &own),
        None => super::names::bound_name(name, facts.workplaces),
    }?;
    let own = row.workplace.as_ref().is_some_and(|_| {
        workplace(row, None, facts, decisions).is_ok_and(|(at, _)| at == Some(site))
    });
    namesakes(row, name, (own.then_some(site), own), facts, decisions)
        .is_empty()
        .then_some(site)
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
    let places = entity_places(row, facts, decisions)?;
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
    Ok(match workplace(row, unit, facts, decisions) {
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
                let (at, named) = workplace(row, None, facts, decisions)?;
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
    if workplace.is_some() && workplace == named_workplace(row, facts, decisions) {
        return None;
    }
    let Some(name) = &row.org_unit else {
        return workplace.is_none().then_some("no_place");
    };
    // A sheet with one place counts the departments of that workplace only.
    let at = (workplace, row.file_place && workplace.is_some());
    Some(match decisions.unit_map.get(&answer_key(row, name, true)) {
        Some(None) => "unit_left_unplaced",
        _ if namesakes(row, name, at, facts, decisions).len() > 1 => "unit_ambiguous",
        _ => "unit_unknown",
    })
}
