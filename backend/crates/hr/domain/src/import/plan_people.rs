//! BW-10 the planner's two person checks: who a row that names nobody on file
//! may be, and what a row does to the person its employee number (or the
//! operator's pick) names.

use super::plan::{
    Candidate, Decisions, Deferred, ENTITY_UNDECIDED, FactChange, FieldChange, ImportRow, OnFile,
    PlanFacts, PlannedRow,
};
use super::plan_dates::{Standing, end_changes, leave_changes};
use super::plan_identity::{candidate, other_birthday};
use super::plan_same_place::{same_unit, same_workplace, unit_sides, workplace_sides};
use super::plan_status::status_of;

/// People of the same name (spaces ignored) a row may be when neither its employee number nor its
/// registration number is on file; a differing date of birth rules one out.
pub(super) fn unresolved(
    base: PlannedRow,
    row: &ImportRow,
    birth: Option<time::Date>,
    facts: &PlanFacts<'_>,
) -> PlannedRow {
    let candidates: Vec<Candidate> = facts
        .people
        .iter()
        .filter(|p| p.name_key == row.name_key)
        .filter_map(|p| {
            let basis = match (birth, p.birth_date) {
                (Some(a), Some(b)) if a == b => "name_birth_date",
                (Some(_), Some(_)) => return None,
                // The birth date in the row's registration number only says who it may be: a record
                // can hold another one, a lunar birthday, for the same person.
                (None, Some(b)) if row.number_birth_date == Some(b) => "name_birth_date",
                _ => "name_only",
            };
            Some(candidate(p, basis))
        })
        .collect();
    PlannedRow {
        outcome: "unresolved_identity",
        candidates,
        ..base
    }
}

/// `birth`: the file's date of birth, which must agree with the person's; `born`: that or the one the row's registration
/// number says, which only fills an empty one.
pub(super) fn existing(
    base: PlannedRow,
    row: &ImportRow,
    person: &OnFile,
    hire: Option<time::Date>,
    (birth, born): (Option<time::Date>, Option<time::Date>),
    decisions: &Decisions,
    facts: &PlanFacts<'_>,
) -> PlannedRow {
    if row.name_key != person.name_key {
        return refused(base, "identity_mismatch", "name");
    }
    let Ok(other_birthday) = other_birthday(row, person, birth) else {
        return refused(base, "identity_mismatch", "birth_date");
    };
    // A hire date after someone left, on a row that does not say they left, is their rehire.
    let says_left = row.exit_date.is_some() || status_of(row, decisions) == Ok(Some("EXITED"));
    let rehire = hire.filter(|hire| {
        person.status == "EXITED" && !says_left && person.exit_date.is_some_and(|exit| *hire > exit)
    });
    if hire.is_some_and(|hire| {
        rehire.is_none()
            && !person.period_starts.is_empty()
            && !person.period_starts.contains(&hire)
    }) {
        return refused(base, "identity_mismatch", "hire_date");
    }
    if row.matches_person_rrn(person) == Some(false) {
        return refused(base, "identity_mismatch", "rrn");
    }
    let (mut diff, mut deferred) = (Vec::new(), Vec::new());
    for (field, file, on_file) in [
        ("job", &row.job, &person.job),
        ("position", &row.position, &person.position),
        ("worksite_name", &row.worksite_name, &person.worksite_name),
        (
            "worksite_address",
            &row.worksite_address,
            &person.worksite_address,
        ),
    ] {
        let Some(to) = file.as_ref().filter(|to| Some(*to) != on_file.as_ref()) else {
            continue;
        };
        // Once live a title changes by an order with a date, as a department does. The job is a
        // plain correction, as on the record. A worksite is written with its address: the order for
        // several people does not take one yet.
        let route = match field {
            "position" if !facts.setup => Some("lifecycle_transfer"),
            "worksite_name" if beside_old_address(row, person) => Some("worksite_address"),
            _ => None,
        };
        if let Some(route) = route {
            deferred.push(Deferred {
                field,
                from: on_file.clone(),
                to: Some(to.clone()),
                route,
            });
        } else {
            diff.push(FieldChange {
                field,
                from: on_file.clone(),
                to: to.clone(),
            });
        }
    }
    if let (Some(born), None) = (born, person.birth_date) {
        diff.push(FieldChange {
            field: "birth_date",
            from: None,
            to: born.to_string(),
        });
    }
    deferred.extend(other_birthday);
    // Employment type fills an empty profile (the person has none yet, MR-7); a
    // different one is a correction (BW-18), never an import overwrite.
    let (kind, unmapped) = employment_type(row.employment_type.as_ref(), decisions);
    deferred.extend(unmapped);
    let standing = Standing {
        hire: hire.or_else(|| person.period_starts.last().copied()),
        setup: facts.setup,
        rehire: rehire.is_some(),
    };
    match (kind, &person.employment_type) {
        (Some(to), None) => diff.push(FieldChange {
            field: "employment_type",
            from: None,
            to,
        }),
        (Some(to), Some(on_file)) if &to != on_file => deferred.push(Deferred {
            field: "employment_type",
            from: Some(on_file.clone()),
            to: Some(to),
            route: "correction",
        }),
        _ => {}
    }
    // r3:worst-case-22: a legal entity the file names that is not the person's
    // is a group transfer (or a mistake in the file), never a personnel order: a
    // reassignment cannot cross a legal entity, and the import never moves
    // anyone between legal entities.
    let entity_moves = person
        .workplace_id
        .zip(
            facts
                .company_workplaces
                .get(&super::company_review::company_key(row)),
        )
        .is_some_and(|(from, places)| !places.contains(&from));
    // Nobody placed them yet: the place the file fills in is written, and what does not read to
    // one is done in the queue of people with no workplace.
    let (first_place, placed) =
        super::plan_first_place::first_place(row, person, facts, decisions).unzip();
    diff.extend(placed.into_iter().flatten());
    let unplaced = person.workplace_id.is_none() && first_place.is_none();
    let move_route = match (entity_moves, unplaced) {
        (true, _) => "entity_transfer",
        (_, true) => "placement",
        _ => "lifecycle_transfer",
    };
    if entity_moves || unplaced && !row.company.is_empty() && row.company != person.company {
        deferred.push(Deferred {
            field: "company",
            from: Some(person.company.clone()).filter(|company| company != ENTITY_UNDECIDED),
            to: Some(row.company.clone()),
            route: move_route,
        });
    }
    let joins = first_place.as_ref().and_then(|place| place.org_unit_id);
    let queued = (first_place.as_ref()).is_some_and(|p| p.unresolved_org_unit.is_some());
    let at = (first_place.as_ref().map(|place| place.workplace_id)).or(person.workplace_id);
    let on_file = (person, entity_moves);
    let route_of = |crosses| {
        if crosses {
            "entity_transfer"
        } else {
            move_route
        }
    };
    if let Some(unit) = &row.org_unit
        && joins.is_none()
        && !same_unit(row, unit, on_file, facts, decisions)
        // A cell that names their workplace put them directly under it.
        && !(person.org_unit.is_none()
            && at.is_some()
            && super::plan_place::named_workplace(row, facts, decisions) == at)
    {
        let (from, to, crosses) = unit_sides(row, unit, on_file, facts, decisions);
        deferred.push(Deferred {
            field: "org_unit",
            from,
            to,
            route: if queued {
                "placement"
            } else {
                route_of(crosses)
            },
        });
    }
    if let Some(text) = &row.workplace
        && first_place.is_none()
        && !same_workplace(row, text, on_file, facts, decisions)
    {
        let (from, to, crosses) = workplace_sides(row, text, on_file, facts, decisions);
        deferred.push(Deferred {
            field: "workplace",
            from,
            to,
            route: route_of(crosses),
        });
    }
    deferred.extend(status_and_number(row, person, decisions));
    // A person who came in without a hire date gets it through a correction, which
    // re-dates the employment; the import only names it.
    if let Some(hire) = hire.filter(|_| person.period_starts.is_empty()) {
        deferred.push(Deferred {
            field: "hire_date",
            from: None,
            to: Some(hire.to_string()),
            route: "correction",
        });
    }
    deferred.extend(exit_change(row, person, says_left, rehire));
    // A roster fact is a low-risk correction: a different value replaces the recorded one.
    let (mut row_facts, mut unread) = (row.facts.clone(), row.facts_unread.clone());
    super::facts::hold_inconsistent(
        &mut row_facts,
        &mut unread,
        (
            person.facts.get("nationality").map(String::as_str),
            person.facts.get("residence_status").map(String::as_str),
        ),
        hire.or_else(|| person.period_starts.last().copied()),
    );
    let mut fact_changes: Vec<FactChange> = row_facts
        .iter()
        .filter(|(field, to)| person.facts.get(*field) != Some(*to))
        .map(|(field, to)| FactChange {
            field: field.clone(),
            from: person.facts.get(field).cloned(),
            to: to.clone(),
        })
        .collect();
    let dated = end_changes(row, person, &standing)
        .and_then(|ends| Ok((ends, leave_changes(row, person, decisions)?)));
    match dated {
        Ok(((written, held), leave)) => {
            fact_changes.extend(written);
            deferred.extend(held.into_iter().chain(leave));
        }
        Err((code, field)) => {
            let mut held = refused(base, code, field);
            if code == "end_before_contract_start" {
                (held.refusal_recorded).clone_from(&person.contract_start_date);
            }
            return held;
        }
    }
    // No order moves someone who left: their rehire takes the values, or nothing does.
    if person.status == "EXITED" {
        let orders = [
            "lifecycle_transfer",
            "worksite_address",
            "entity_transfer",
            "placement",
            "lifecycle",
            "leave",
        ];
        for held in deferred.iter_mut().filter(|d| orders.contains(&d.route)) {
            held.route = ["former", "rehire"][usize::from(rehire.is_some())];
        }
    }
    // The staged facts and the mobile phone, by name: their values stay in the stage.
    let mut staged_facts = row.staged_facts.clone();
    staged_facts.extend(row.has_phone.then(|| "phone".to_owned()));
    // The first registration number on record is written from the stage, as for a new person,
    // and brings its type; a type alone is a correction.
    let typed = (row.id_type.as_deref()).and_then(crate::profile::identity::parse_id_type_import);
    if row.has_rrn
        && row.identity_hash().is_some()
        && person.rrn_hmac.is_none()
        && person.rrn_hmac_v2.is_none()
    {
        staged_facts.push("rrn".into());
    } else if let Some(typed) = typed.filter(|t| person.id_type.as_deref() != Some(t.as_str())) {
        deferred.push(Deferred {
            field: "id_type",
            from: person.id_type.clone(),
            to: Some(typed.as_str().to_owned()),
            route: "correction",
        });
    }
    PlannedRow {
        // The run's plan weighs a staged fact against the record at the uploader's read level.
        outcome: if diff.is_empty() && fact_changes.is_empty() && staged_facts.is_empty() {
            "unchanged"
        } else {
            "update"
        },
        facts: fact_changes,
        facts_unread: unread,
        staged_facts,
        employee_id: Some(person.id),
        employee_number: person.employee_number.clone(),
        observed: Some(person.observed.clone()),
        diff,
        deferred,
        first_place,
        ..base
    }
}

pub(super) fn refused(mut row: PlannedRow, code: &'static str, field: &'static str) -> PlannedRow {
    row.outcome = "refused";
    row.facts.clear();
    row.refusal_code = Some(code);
    row.refusal_field = Some(field);
    row
}

#[path = "plan_person_values.rs"]
mod values;
pub(super) use values::employment_type;
use values::{beside_old_address, exit_change, status_and_number};
