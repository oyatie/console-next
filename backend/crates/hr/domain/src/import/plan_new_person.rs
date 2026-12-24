// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a row makes of somebody the console does not know yet.

use super::plan_place;
use super::plan_status;
use crate::import::plan::{Decisions, Deferred, ImportRow, NewPerson, PlanFacts, PlannedRow};
use crate::import::plan_cells_id::resolve_new_person_id_type;
use crate::import::plan_dates::{ends, leave_without_status};
use crate::import::plan_people::refused;

pub(super) fn new_person(
    base: PlannedRow,
    row: &ImportRow,
    (hire, exit, birth): (Option<time::Date>, Option<time::Date>, Option<time::Date>),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> PlannedRow {
    // r3:hire-16: the profile's dated ends, as typed dates or refused.
    let [contract_end_date, probation_end_date] = match ends(row, hire) {
        Ok(ends) => ends,
        Err((code, field)) => return refused(base, code, field),
    };
    let (status, leave) = match plan_status::new_status(row, (hire, exit), facts, decisions) {
        Ok(status) => status,
        Err((code, field)) => return refused(base, code, field),
    };
    let id_type = match resolve_new_person_id_type(row, status, birth, facts, decisions) {
        Ok(id_type) => id_type.map(|t| t.as_str().to_owned()),
        Err((code, field)) => return refused(base, code, field),
    };
    let (kind, unmapped) =
        crate::import::plan_people::employment_type(row.employment_type.as_ref(), decisions);
    // A former employee keeps the unit text of the file and is bound to no
    // unit; r3:hire-22: the workplace of their work location (or unit) is their
    // workplace at exit, so their legal entity is known (none when the two
    // disagree: no guess).
    // A current one is bound and placed (MR-7).
    let mut left = false;
    let (org_unit, org_unit_id, unresolved, workplace, workplace_name) = if status == "EXITED" {
        let theirs = plan_place::entity_workplaces(row, facts, decisions, true);
        let read = theirs.as_ref().map(|workplaces| PlanFacts {
            workplaces,
            ..*facts
        });
        let read = read.as_ref().unwrap_or(facts);
        let (unit, _) = plan_place::unit_in_place(row, read, decisions);
        let at_exit = plan_place::workplace(row, unit, read, decisions)
            .ok()
            .and_then(|(workplace, _)| workplace)
            .or_else(|| plan_place::named_workplace(row, facts, decisions))
            .filter(|w| {
                row.company.is_empty() && row.company_brn.is_none()
                    || facts
                        .company_workplaces
                        .get(&crate::import::company_review::company_key(row))
                        .is_some_and(|places| places.contains(w))
            })
            // Naming no workplace, their employer's: its one workplace, else its primary.
            .or_else(|| {
                let (primary, places) =
                    crate::import::plan_employer::employer(row, facts, decisions);
                let one = places.and_then(|p| (p.len() == 1).then(|| p[0]));
                row.workplace.is_none().then(|| one.or(primary)).flatten()
            });
        (row.org_unit.clone(), None, None, at_exit, None)
    } else {
        let Ok(at) = plan_place::current_place(row, facts, decisions) else {
            return refused(base, "workplace_conflict", "workplace");
        };
        left = at.left;
        (
            // A path the file gives records the department under its own name.
            (row.org_unit.as_deref())
                .filter(|_| at.unit.is_some())
                .map(|text| crate::import::unit_path::unit_name(text, facts.units).to_owned()),
            at.unit,
            at.unresolved,
            at.workplace,
            at.named,
        )
    };
    // Read within the employer once it is confirmed: not unknown yet, so not asked about.
    let waiting = plan_place::awaits_employer(row, decisions);
    // The employment profile holds the end dates and only an employment type makes one: without
    // it they are held, and so is a leave the status does not say the person is on.
    let mut deferred = Vec::from_iter(unmapped.clone());
    if kind.is_none() {
        let ends = [
            ("contract_end_date", &contract_end_date),
            ("probation_end_date", &probation_end_date),
        ];
        deferred.extend(ends.into_iter().filter_map(|(field, end)| {
            Some(Deferred {
                field,
                from: None,
                to: Some(end.clone()?),
                route: "employment_type",
            })
        }));
    }
    deferred.extend(leave_without_status(row, status, decisions));
    let (first, held) = crate::import::facts::first_records(row, hire);
    PlannedRow {
        new_person: Some(NewPerson {
            employee_number: row.employee_number.clone(),
            employee_number_source: row.employee_number.as_ref().map(|_| "file"),
            status,
            hire_date: hire.map(|d| d.to_string()),
            exit_date: exit.map(|d| d.to_string()),
            birth_date: birth.map(|d| d.to_string()),
            org_unit,
            org_unit_id,
            migrated_former: status == "EXITED",
            workplace_id: workplace,
            employment_type: kind,
            data_health_flags: plan_status::backfill(
                row,
                hire.is_none(),
                facts.setup && leave.is_some(),
                facts.setup && unmapped.is_some(),
            ),
            unresolved_org_unit: unresolved.clone(),
            org_unit_path: (row.org_unit.as_deref())
                .map(|text| crate::import::unit_path::unit_path(text, facts.units))
                .unwrap_or_default(),
            leave,
            unplaced_reason: if left {
                Some("unit_left_unplaced")
            } else {
                (status != "EXITED")
                    .then(|| {
                        plan_place::unplaced_reason(row, org_unit_id, workplace, facts, decisions)
                    })
                    .flatten()
            },
            sex: row.sex.clone(),
            contract_end_date,
            probation_end_date,
            id_type,
        }),
        facts: first,
        facts_unread: held,
        staged_facts: row.staged_facts.clone(),
        unit_name: unresolved.filter(|_| !left && !waiting),
        workplace_name: workplace_name.filter(|_| !waiting),
        deferred,
        ..base
    }
}
