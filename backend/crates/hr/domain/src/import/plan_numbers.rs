// SPDX-License-Identifier: LicenseRef-Proprietary
//! The employee numbers of a plan's new people.

use super::numbering::Numbering;
use super::plan::{Decisions, PlannedRow};
use super::plan_rows::refused;

/// IMPORT-2: the employee number of every new person, previewed: the file's own
/// (refused if someone holds or held it), the operator's, else the tenant rule's
/// next number — or none ("no employee number assigned") when the tenant keeps
/// them for review.
pub(super) fn assign(planned: &mut [PlannedRow], decisions: &Decisions, numbering: &Numbering) {
    let mut numbering = numbering.clone();
    for row in planned.iter_mut().filter(|row| row.outcome == "insert") {
        if let Some(number) = row
            .new_person
            .as_ref()
            .and_then(|p| p.employee_number.clone())
            && !numbering.taken.insert(number)
        {
            *row = refused(row.clone(), "employee_number_taken", "employee_number");
        }
    }
    for row in planned.iter_mut().filter(|row| row.outcome == "insert") {
        let manual = decisions.employee_numbers.get(&row.source_key).cloned();
        let Some(person) = row.new_person.as_mut() else {
            continue;
        };
        if person.employee_number.is_some() {
            continue;
        }
        let (number, source) = match manual {
            Some(number) if numbering.taken.insert(number.clone()) => (number, "manual"),
            Some(_) => {
                *row = refused(row.clone(), "employee_number_taken", "employee_number");
                continue;
            }
            None if numbering.assign => {
                let rule = numbering.rule_for(person.workplace_id);
                (numbering.next(&rule), "rule")
            }
            None => continue,
        };
        person.employee_number = Some(number.clone());
        person.employee_number_source = Some(source);
        row.employee_number = Some(number);
    }
}
