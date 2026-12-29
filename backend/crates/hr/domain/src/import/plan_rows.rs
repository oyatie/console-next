//! BW-10 the planner: every candidate row of a run → one [`PlannedRow`].
//!
//! 1. An excluded row is only excluded.
//! 2. An employee number used twice in the file, or two rows that resolve to
//!    one person, are refused (`duplicate_in_file`): nobody guesses which row
//!    wins.
//! 3. An employee number on file is that person: an update of the fields
//!    import may write (duties, mobile phone, an empty date of birth, employment
//!    type, contract end or probation end), never of name, status, exit date,
//!    leave dates, department or legal entity — those come back as `deferred` with
//!    the flow that does them, and once live so do the title, a changed work
//!    location and a changed contract or probation end. Someone nobody had placed
//!    takes the legal entity, workplace and department the row names, as a new
//!    person does (`plan_first_place`). A
//!    name, date of birth or hire date that contradicts the person on file is
//!    `identity_mismatch` (a correction request, BW-17).
//! 4. A row without an employee number, or with one nobody has, waits for the
//!    operator's pick (`unresolved_identity`) when someone on file has its name
//!    and neither a birth date nor a registration number says it is somebody
//!    else; never an automatic name match. One person's name alone asks nothing
//!    of a row with a number of its own while another row names that person.
//! 5. A new person's hire date is optional (flagged `missing_hire_date` when
//!    absent, never refused); a future one is pending hire
//!    (PRE_HIRE); an exit date loads a former employee as EXITED only while no
//!    payroll period is approved. A current one is bound to the unit its name
//!    resolves to (or the operator's mapping), else comes in unplaced with the
//!    name kept; it is placed at the workplace of the unit, else of the
//!    workplace text, and a unit and a workplace text that disagree are refused
//!    (MR-7).
//! 6. IMPORT-2: identity is the employee number or an alias, then the resident
//!    registration number hash (`plan_identity`); a stated employment status
//!    (leave of absence with its start) is a setup fact of a new person
//!    (`plan_status`); a new person without an employee number gets the rule's
//!    next number in the preview, or none ("no employee number assigned").

use std::collections::{BTreeMap, BTreeSet};

use super::exit_day;
use super::plan::{Decisions, ImportRow, PlanFacts, PlannedRow};
use super::plan_cells_id::{
    apply_cell_overrides, is_pre_hire_not_issued_candidate, new_identity_refusal,
    not_issued_key_counts, parse_plan_date, validate_row_id_precheck,
};
use super::plan_group;
use super::plan_identity::{Identity, candidate, identify};
use super::plan_numbers;
use super::plan_people::{existing, refused};
use super::plan_place;
use super::plan_status;

/// The plan of every row, in file order.
#[must_use]
pub fn plan_rows(
    rows: &[ImportRow],
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Vec<PlannedRow> {
    let rows = apply_cell_overrides(rows, decisions, facts.today);
    let mut numbers: BTreeMap<&str, usize> = BTreeMap::new();
    let mut identity_numbers: BTreeMap<&[u8], usize> = BTreeMap::new();
    for row in &rows {
        if decisions.exclusions.contains_key(&row.source_key) {
            continue;
        }
        if let Some(number) = row.employee_number.as_deref() {
            *numbers.entry(number).or_default() += 1;
        }
        if let Some(hash) = row.identity_hash() {
            *identity_numbers.entry(hash).or_default() += 1;
        }
    }
    let active_rows: Vec<ImportRow> = rows
        .iter()
        .filter(|r| !decisions.exclusions.contains_key(&r.source_key))
        .cloned()
        .collect();
    let not_issued_keys = not_issued_key_counts(&active_rows, facts, decisions);
    let plan = |row: &ImportRow, twice: (bool, bool, bool), pick: Option<Option<uuid::Uuid>>| {
        let mut planned = plan_row(row, twice, pick, facts, decisions);
        exit_day::name_unused(row, &mut planned);
        planned
    };
    let mut planned: Vec<PlannedRow> = rows
        .iter()
        .map(|row| {
            let twice = row
                .employee_number
                .as_deref()
                .is_some_and(|number| numbers.get(number).copied().unwrap_or(0) > 1);
            let rrn_twice = row
                .identity_hash()
                .and_then(|hash| identity_numbers.get(hash))
                .is_some_and(|n| *n > 1);
            let dup_pre_hire = is_pre_hire_not_issued_candidate(row, facts, decisions)
                && row
                    .birth_date
                    .as_deref()
                    .and_then(|raw| parse_plan_date(raw, "birth_date").ok())
                    .is_some_and(|b| {
                        not_issued_keys
                            .get(&(row.name_key.clone(), b))
                            .copied()
                            .unwrap_or(0)
                            > 1
                    });
            let pick = decisions.identity.get(&row.source_key);
            let pick = pick.map(|pick| pick.employee_id);
            plan(row, (twice, rrn_twice, dup_pre_hire), pick)
        })
        .collect();
    // The file tells two people of one name apart by their numbers: whom another row names is not asked about.
    let named: BTreeSet<uuid::Uuid> = (planned.iter())
        .filter(|row| matches!(row.outcome, "update" | "unchanged"))
        .filter(|row| row.matched_by != Some("pick"))
        .filter_map(|row| row.employee_id)
        .collect();
    for (row, planned) in rows.iter().zip(&mut planned) {
        if planned.outcome == "unresolved_identity" && row.employee_number.is_some() {
            let asked = planned.candidates.len();
            (planned.candidates)
                .retain(|c| c.basis != "name_only" || !named.contains(&c.employee_id));
            if asked > 0 && planned.candidates.is_empty() {
                *planned = plan(row, (false, false, false), Some(None));
            }
        }
    }
    // Two rows that resolve to one person (an employee number and a pick, or two picks).
    let mut targets: BTreeMap<uuid::Uuid, usize> = BTreeMap::new();
    for row in &planned {
        if let (Some(id), "update" | "unchanged") = (row.employee_id, row.outcome) {
            *targets.entry(id).or_default() += 1;
        }
    }
    for row in &mut planned {
        if row
            .employee_id
            .is_some_and(|id| targets.get(&id).is_some_and(|n| *n > 1))
        {
            *row = refused(row.clone(), "duplicate_in_file", "employee_number");
        }
    }
    plan_numbers::assign(&mut planned, decisions, facts.numbering);
    plan_group::apply(&mut planned, decisions);
    planned
}

fn plan_row(
    row: &ImportRow,
    (twice, rrn_twice, dup_pre_hire): (bool, bool, bool),
    pick: Option<Option<uuid::Uuid>>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> PlannedRow {
    let base = PlannedRow {
        source_key: row.source_key.clone(),
        sheet: row.sheet.clone(),
        row: row.row,
        name: row.name.clone(),
        outcome: "insert",
        employee_id: None,
        employee_number: row.employee_number.clone(),
        observed: None,
        diff: Vec::new(),
        deferred: Vec::new(),
        new_person: None,
        first_place: None,
        refusal_code: None,
        refusal_field: None,
        refusal_recorded: None,
        unit_name: None,
        workplace_name: None,
        candidates: Vec::new(),
        exclusion_code: None,
        matched_by: None,
        facts: Vec::new(),
        facts_unread: row.facts_unread.clone(),
        staged_facts: Vec::new(),
        staged_kept: Vec::new(),
        exit_cells: Vec::new(),
    };
    if let Some(excluded) = decisions.exclusions.get(&row.source_key) {
        return PlannedRow {
            outcome: "excluded",
            exclusion_code: Some(excluded.reason_code.clone()),
            ..base
        };
    }
    if twice {
        return refused(base, "duplicate_in_file", "employee_number");
    }
    if rrn_twice {
        return refused(base, "duplicate_in_file", "rrn");
    }
    if dup_pre_hire {
        return refused(base, "duplicate_in_file", "birth_date");
    }
    if let Err((code, field)) = validate_row_id_precheck(row, None) {
        return refused(base, code, field);
    }
    let mut dates = [None; 3];
    for (slot, (field, raw)) in dates.iter_mut().zip([
        ("hire_date", &row.hire_date),
        ("exit_date", &row.exit_date),
        ("birth_date", &row.birth_date),
    ]) {
        if let Some(raw) = raw {
            match parse_plan_date(raw, field) {
                Ok(date) => *slot = Some(date),
                Err((code, f)) => return refused(base, code, f),
            }
        }
    }
    if let Some(code) = row.exit_unread {
        return refused(base, code, exit_day::EXIT_DATE);
    }
    let [hire, exit, birth] = dates;
    if birth.is_some_and(|birth| birth > facts.today) {
        return refused(base, "invalid_date", "birth_date");
    }
    let born = birth.or(row.number_birth_date.filter(|birth| *birth <= facts.today));
    if let Err((code, field)) = plan_status::status_of(row, decisions) {
        return refused(base, code, field);
    }
    match identify(base.clone(), row, birth, facts, pick) {
        Identity::Known(person, how) => {
            if let Err((code, field)) = validate_row_id_precheck(row, Some(&person.status)) {
                return refused(base, code, field);
            }
            let planned = existing(base, row, person, hire, (birth, born), decisions, facts);
            PlannedRow {
                matched_by: Some(how),
                // The person the row's number found, for the operator to compare and correct.
                candidates: if planned.outcome == "refused" && planned.candidates.is_empty() {
                    vec![candidate(person, how)]
                } else {
                    planned.candidates
                },
                ..planned
            }
        }
        Identity::New => match new_identity_refusal(row) {
            Some(code) => refused(base, code, "rrn"),
            None => new_person(base, row, (hire, exit, born), facts, decisions),
        },
        Identity::Settled(planned) => *planned,
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;

#[path = "plan_new_person.rs"]
mod new_person;
use new_person::new_person;
