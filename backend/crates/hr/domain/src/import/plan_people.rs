//! BW-10 the planner's two person checks: who a row without an employee number
//! may be, and what a row does to the person its employee number (or the
//! operator's pick) names.

use super::normalize::employment_type_code;
use super::plan::{
    Candidate, Decisions, Deferred, FieldChange, ImportRow, OnFile, PlanFacts, PlannedRow,
};
use super::plan_identity::candidate;
use super::plan_rows::refused;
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
    // A refusal names the person, so the screen can link their correction.
    let base = PlannedRow {
        employee_id: Some(person.id),
        ..base
    };
    // Before go-live a corrected name or hire date applies as a correction (the person page's path
    // in setup); a new name only for the person both the employee number and the registration
    // number name, so neither a mistyped number nor swapped registration numbers rename anyone.
    let mut corrections = Vec::new();
    // A pending hire whose new date has come is started, not corrected (the correction refuses it).
    let corrects =
        |hire: &time::Date| facts.setup && !(person.status == "PRE_HIRE" && *hire <= facts.today);
    if row.name_key != person.name_key {
        let numbered = (row.employee_number.as_deref()).is_some_and(|n| {
            person.employee_number.as_deref() == Some(n) || person.aliases.iter().any(|a| a == n)
        });
        if !(facts.setup && numbered && row.matches_person_rrn(person) == Some(true)) {
            return refused(base, "identity_mismatch", "name");
        }
        corrections.push(FieldChange {
            field: "name",
            from: Some(person.name.clone()),
            to: row.name.clone(),
        });
    }
    if let (Some(a), Some(b)) = (birth, person.birth_date)
        && a != b
    {
        return refused(base, "identity_mismatch", "birth_date");
    }
    // A hire date after someone left, on a row that does not say they left, is their rehire.
    let rehire = hire.filter(|hire| {
        person.status == "EXITED"
            && row.exit_date.is_none()
            && person.exit_date.is_some_and(|exit| *hire > exit)
    });
    if hire.is_some_and(|hire| {
        rehire.is_none()
            && !person.period_starts.is_empty()
            && !person.period_starts.contains(&hire)
    }) {
        let Some(hire) = hire.filter(|hire| corrects(hire)) else {
            return refused(base, "identity_mismatch", "hire_date");
        };
        corrections.push(FieldChange {
            field: "hire_date",
            from: person.period_starts.last().map(ToString::to_string),
            to: hire.to_string(),
        });
    }
    if row.matches_person_rrn(person) == Some(false) {
        return refused(base, "identity_mismatch", "rrn");
    }
    let mut diff = corrections;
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
        if let Some(to) = file
            && Some(to) != on_file.as_ref()
        {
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
    let mut deferred = Vec::new();
    // Employment type fills an empty profile (the person has none yet, MR-7); a
    // different one is a correction (BW-18), never an import overwrite.
    let (kind, unmapped) = employment_type(row.employment_type.as_ref(), decisions);
    deferred.extend(unmapped);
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
    if entity_moves {
        deferred.push(Deferred {
            field: "company",
            from: Some(person.company.clone()),
            to: Some(row.company.clone()),
            route: "entity_transfer",
        });
    }
    if let Some(unit) = &row.org_unit
        && Some(unit) != person.org_unit.as_ref()
        // Compared by legal entity and full path: the cell, read in the row's entity,
        // still names the department on file.
        && !(person.org_unit_id).is_some_and(|on_file| {
            super::plan_place::namesakes(row, unit, (None, false), facts, decisions).contains(&on_file)
        })
    {
        deferred.push(Deferred {
            field: "org_unit",
            from: person.org_unit.clone(),
            to: Some(unit.clone()),
            route: if entity_moves {
                "entity_transfer"
            } else {
                "lifecycle_transfer"
            },
        });
    }
    deferred.extend(status_and_number(row, person, decisions));
    // A person who came in without a hire date gets it through a correction, which
    // re-dates the employment: applied before go-live, after it only named.
    if let Some(hire) = hire.filter(|_| person.period_starts.is_empty()) {
        if corrects(&hire) {
            diff.push(FieldChange {
                field: "hire_date",
                from: None,
                to: hire.to_string(),
            });
        } else {
            deferred.push(Deferred {
                field: "hire_date",
                from: None,
                to: Some(hire.to_string()),
                route: "correction",
            });
        }
    }
    match (person.status.as_str(), &row.exit_date) {
        ("EXITED", None) => deferred.push(Deferred {
            field: "employment_status",
            from: Some(person.status.clone()),
            to: rehire.map(|hire| hire.to_string()),
            route: "rehire",
        }),
        ("EXITED", Some(_)) => {}
        (_, Some(exit)) => deferred.push(Deferred {
            field: "exit_date",
            from: person.exit_date.map(|d| d.to_string()),
            to: Some(exit.clone()),
            route: "exit_case",
        }),
        _ => {}
    }
    PlannedRow {
        outcome: if diff.is_empty() {
            "unchanged"
        } else {
            "update"
        },
        employee_id: Some(person.id),
        employee_number: person.employee_number.clone(),
        observed: Some(person.observed.clone()),
        diff,
        deferred,
        ..base
    }
}

/// IMPORT-2: a stated status or an employee number that differs from the person
/// on file is never written by import; it comes back with the flow that does it.
fn status_and_number(row: &ImportRow, person: &OnFile, decisions: &Decisions) -> Vec<Deferred> {
    let mut out = Vec::new();
    if let Ok(Some(status)) = status_of(row, decisions)
        && status != person.status
        && !matches!(
            (status, person.status.as_str()),
            ("EXITED", _) | (_, "EXITED")
        )
    {
        out.push(Deferred {
            field: "employment_status",
            from: Some(person.status.clone()),
            to: Some(status.to_owned()),
            route: if status == "ON_LEAVE" {
                "leave"
            } else {
                "lifecycle"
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
