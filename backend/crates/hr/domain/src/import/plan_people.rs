//! BW-10 the planner's two person checks: who a row without an employee number
//! may be, and what a row does to the person its employee number (or the
//! operator's pick) names.

use super::normalize::employment_type_code;
use super::plan::{
    Candidate, Decisions, Deferred, ENTITY_UNDECIDED, FactChange, FieldChange, ImportRow, OnFile,
    PlanFacts, PlannedRow,
};
use super::plan_cells_id::parse_plan_date;
use super::plan_dates::{Standing, end_changes, leave_changes};
use super::plan_identity::candidate;
use super::plan_same_place::{same_unit, same_workplace, unit_sides, workplace_name};
use super::plan_status::status_of;

/// People of the same name (spaces ignored) a row without an employee number
/// may be; a differing date of birth rules one out.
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

pub(super) fn existing(
    base: PlannedRow,
    row: &ImportRow,
    person: &OnFile,
    hire: Option<time::Date>,
    birth: Option<time::Date>,
    decisions: &Decisions,
    facts: &PlanFacts<'_>,
) -> PlannedRow {
    if row.name_key != person.name_key {
        return refused(base, "identity_mismatch", "name");
    }
    if let (Some(a), Some(b)) = (birth, person.birth_date)
        && a != b
    {
        return refused(base, "identity_mismatch", "birth_date");
    }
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
        // Once live a title changes by an order with a date, as a department does, and so does
        // a recorded place of work. The job is a plain correction, as on the record.
        let ordered = match field {
            "job" => false,
            "position" => true,
            _ => on_file.is_some(),
        };
        if ordered && !facts.setup {
            deferred.push(Deferred {
                field,
                from: on_file.clone(),
                to: Some(to.clone()),
                route: "lifecycle_transfer",
            });
        } else {
            diff.push(FieldChange {
                field,
                from: on_file.clone(),
                to: to.clone(),
            });
        }
    }
    if let (Some(birth), None) = (birth, person.birth_date) {
        diff.push(FieldChange {
            field: "birth_date",
            from: None,
            to: birth.to_string(),
        });
    }
    // Employment type fills an empty profile (the person has none yet, MR-7); a
    // different one is a correction (BW-18), never an import overwrite.
    let (kind, unmapped) = employment_type(row.employment_type.as_ref(), decisions);
    deferred.extend(unmapped);
    let standing = Standing {
        hire: hire.or_else(|| person.period_starts.last().copied()),
        profile: person.has_profile || kind.is_some(),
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
    if let Some(unit) = &row.org_unit
        && joins.is_none()
        && !same_unit(row, unit, on_file, facts, decisions)
        // A cell that names their workplace put them directly under it.
        && !(person.org_unit.is_none()
            && at.is_some()
            && super::plan_place::named_workplace(row, facts, decisions) == at)
    {
        let (from, to) = unit_sides(row, unit, person, facts, decisions);
        deferred.push(Deferred {
            field: "org_unit",
            from,
            to: Some(to),
            route: if queued { "placement" } else { move_route },
        });
    }
    if let Some(text) = &row.workplace
        && first_place.is_none()
        && !same_workplace(row, text, on_file, facts, decisions)
    {
        deferred.push(Deferred {
            field: "workplace",
            from: workplace_name(person.workplace_id, facts).cloned(),
            to: Some(text.clone()),
            route: move_route,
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
    let left = person.exit_date.map(|day| day.to_string());
    let read = |text: &String| {
        parse_plan_date(text, "exit_date")
            .ok()
            .map(|day| day.to_string())
    };
    match (person.status.as_str(), &row.exit_date) {
        ("EXITED", None) if says_left => {}
        ("EXITED", None) => deferred.push(Deferred {
            field: "employment_status",
            from: Some(person.status.clone()),
            to: rehire.map(|hire| hire.to_string()),
            route: "rehire",
        }),
        ("EXITED", Some(exit)) if read(exit) == left => {}
        ("EXITED", Some(exit)) => deferred.push(Deferred {
            field: "exit_date",
            from: left,
            to: read(exit).or_else(|| Some(exit.clone())),
            route: "former",
        }),
        (_, Some(exit)) => deferred.push(Deferred {
            field: "exit_date",
            from: left,
            to: Some(exit.clone()),
            route: "exit_case",
        }),
        _ => {}
    }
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
        Err((code, field)) => return refused(base, code, field),
    }
    // No order moves someone who left: their rehire takes the values, or nothing does.
    if person.status == "EXITED" {
        let orders = [
            "lifecycle_transfer",
            "placement",
            "lifecycle",
            "leave",
            "employment_type",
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

/// IMPORT-2: a stated status or an employee number that differs from the person
/// on file is never written by import; it comes back with the flow that does it.
fn status_and_number(row: &ImportRow, person: &OnFile, decisions: &Decisions) -> Vec<Deferred> {
    let mut out = Vec::new();
    if let Ok(Some(status)) = status_of(row, decisions)
        && status != person.status
        && person.status != "EXITED"
        // An exit date is held itself.
        && !(status == "EXITED" && row.exit_date.is_some())
    {
        out.push(Deferred {
            field: "employment_status",
            from: Some(person.status.clone()),
            to: Some(status.to_owned()),
            // No order makes someone who started a pending hire; a pending hire starts by itself.
            route: match (person.status.as_str(), status) {
                (_, "EXITED") => "exit_case",
                (_, "PRE_HIRE") => "started",
                ("PRE_HIRE", _) => "pre_hire",
                (_, "ON_LEAVE") => "leave",
                _ => "lifecycle",
            },
        });
    }
    if let Some(number) = &row.employee_number
        && person.employee_number.as_ref() != Some(number)
        && !person.aliases.contains(number)
    {
        out.push(Deferred {
            field: "employee_number",
            from: person.employee_number.clone(),
            to: Some(number.clone()),
            route: "employee_number_change",
        });
    }
    out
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

pub(super) fn refused(mut row: PlannedRow, code: &'static str, field: &'static str) -> PlannedRow {
    row.outcome = "refused";
    row.facts.clear();
    row.refusal_code = Some(code);
    row.refusal_field = Some(field);
    row
}
