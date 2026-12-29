//! Who a row is, in order: the operator's pick (unless the row's registration
//! number names someone else on file), the employee number (current,
//! then an alias of an earlier employee number), then the resident or alien
//! registration number: one person on file with that number is that person, so
//! a re-import updates rather than asks (the name must still agree, else
//! `identity_mismatch`). Namesakes are never an identity key: a namesake whose
//! stored number differs is someone else, one with no stored number is a
//! question for the operator (for a row with an employee number nobody has, only
//! when the birth date agrees too). An employee number and a registration number that
//! name two different people are a conflict for the operator, not a merge.

use super::plan::{Candidate, Deferred, ImportRow, OnFile, PlanFacts, PlannedRow};
use super::plan_people::refused;
use super::plan_people::unresolved;

/// What the planner does with a row's identity.
pub(super) enum Identity<'a> {
    /// The person on file, and how they were found.
    Known(&'a OnFile, &'static str),
    New,
    /// A finished plan row (waiting or refused).
    Settled(Box<PlannedRow>),
}

/// A person a row may be, with what tells namesakes (people sharing a name) apart.
pub(super) fn candidate(person: &OnFile, basis: &'static str) -> Candidate {
    Candidate {
        employee_id: person.id,
        employee_number: person.employee_number.clone(),
        status: person.status.clone(),
        basis,
        company: person.company.clone(),
        org_unit: person.org_unit.clone(),
        birth_date_masked: person
            .birth_date
            .map(|d| format!("{}-{:02}-**", d.year(), u8::from(d.month()))),
    }
}

pub(super) fn identify<'a>(
    base: PlannedRow,
    row: &ImportRow,
    birth: Option<time::Date>,
    facts: &PlanFacts<'a>,
    pick: Option<Option<uuid::Uuid>>,
) -> Identity<'a> {
    let people = facts.people;
    let by_rrn: Vec<&OnFile> = people
        .iter()
        .filter(|p| row.matches_person_rrn(p) == Some(true))
        .collect();
    if let Some(pick) = pick {
        // A pick never overrides a registration number on file: picking someone the number does
        // not name (or someone new) is a conflict, not a second holder of the number.
        if !by_rrn.is_empty() && !by_rrn.iter().any(|p| pick == Some(p.id)) {
            return Identity::Settled(Box::new(PlannedRow {
                candidates: by_rrn.iter().map(|p| candidate(p, "rrn")).collect(),
                ..refused(base, "identity_conflict", "rrn")
            }));
        }
        return match pick {
            Some(id) => match people.iter().find(|p| p.id == id) {
                Some(person) => Identity::Known(person, "pick"),
                None => Identity::Settled(Box::new(unresolved(base, row, birth, facts))),
            },
            None => match row.employee_number.as_deref() {
                Some(number) if people.iter().any(|p| holds(p, number)) => Identity::Settled(
                    Box::new(refused(base, "identity_conflict", "employee_number")),
                ),
                _ => Identity::New,
            },
        };
    }
    let by_number = row.employee_number.as_deref().and_then(|number| {
        people
            .iter()
            .find(|p| p.employee_number.as_deref() == Some(number))
            .map(|p| (p, "employee_number"))
            .or_else(|| {
                people
                    .iter()
                    .find(|p| p.aliases.iter().any(|a| a == number))
                    .map(|p| (p, "alias"))
            })
    });
    match (by_number, by_rrn.as_slice()) {
        (Some((person, how)), others) if others.iter().all(|o| o.id == person.id) => {
            Identity::Known(person, how)
        }
        (Some(_), others) => Identity::Settled(Box::new(PlannedRow {
            candidates: others.iter().map(|p| candidate(p, "rrn")).collect(),
            ..refused(base, "identity_conflict", "rrn")
        })),
        (None, [person]) => Identity::Known(person, "rrn"),
        (None, []) => {
            let mut waiting = unresolved(base, row, birth, facts);
            // A namesake whose stored registration number differs from the row's is someone else.
            // A number nobody has says a new person unless name and birth date are both on file.
            waiting.candidates.retain(|c| {
                (row.employee_number.is_none() || c.basis == "name_birth_date")
                    && people
                        .iter()
                        .find(|p| p.id == c.employee_id)
                        .is_none_or(|p| row.matches_person_rrn(p) != Some(false))
            });
            if waiting.candidates.is_empty() {
                Identity::New
            } else {
                Identity::Settled(Box::new(waiting))
            }
        }
        (None, many) => Identity::Settled(Box::new(PlannedRow {
            outcome: "unresolved_identity",
            candidates: many.iter().map(|p| candidate(p, "rrn")).collect(),
            ..base
        })),
    }
}

fn holds(person: &OnFile, number: &str) -> bool {
    person.employee_number.as_deref() == Some(number) || person.aliases.iter().any(|a| a == number)
}

/// The file's birthday where the record has another: left to a correction when the registration number is the same, so the
/// person is too (a lunar birthday, say), and an error when no number says so.
pub(super) fn other_birthday(
    row: &ImportRow,
    person: &OnFile,
    birth: Option<time::Date>,
) -> Result<Option<Deferred>, ()> {
    match birth.zip(person.birth_date) {
        Some((file, on_file)) if file != on_file => {
            if row.matches_person_rrn(person) != Some(true) {
                return Err(());
            }
            Ok(Some(Deferred {
                field: "birth_date",
                from: Some(on_file.to_string()),
                to: Some(file.to_string()),
                route: "correction",
            }))
        }
        _ => Ok(None),
    }
}
