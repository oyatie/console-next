// SPDX-License-Identifier: LicenseRef-Proprietary
//! A row's status, employee number, employment type and worksite against the person's.

use super::super::normalize::employment_type_code;
use super::super::plan::{Decisions, Deferred, ImportRow, OnFile};
use super::super::plan_cells_id::parse_plan_date;
use super::super::plan_status::status_of;

/// IMPORT-2: a stated status or an employee number that differs from the person
/// on file is never written by import; it comes back with the flow that does it.
pub(super) fn status_and_number(
    row: &ImportRow,
    person: &OnFile,
    decisions: &Decisions,
) -> Vec<Deferred> {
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

/// Whether a worksite cell waits for an order. Its name and its address are one place: once live
/// neither changes without the other. Before go-live another name without an address waits too:
/// an empty cell deletes nothing, so it would stand beside the old place's address.
pub(super) fn worksite_ordered(field: &str, row: &ImportRow, person: &OnFile, setup: bool) -> bool {
    let differs = |file: &Option<String>, on_file: &Option<String>| {
        file.is_some() && on_file.is_some() && file != on_file
    };
    let renamed = differs(&row.worksite_name, &person.worksite_name);
    if setup {
        field == "worksite_name"
            && renamed
            && person.worksite_address.is_some()
            && row.worksite_address.is_none()
    } else {
        renamed || differs(&row.worksite_address, &person.worksite_address)
    }
}

/// The employment type code of the row: the operator's answer, else the code
/// or a label with one meaning (W02, reported as `auto_mapped`). A label
/// nobody mapped stays empty and comes back deferred (`value_map`), which the
/// review queue makes a blocking question.
pub(in crate::import) fn employment_type(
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

/// The day someone left, or a row that has them at work again: an import writes neither on the
/// record of a person on file.
pub(super) fn exit_change(
    row: &ImportRow,
    person: &OnFile,
    says_left: bool,
    rehire: Option<time::Date>,
) -> Option<Deferred> {
    let left = person.exit_date.map(|day| day.to_string());
    let read = |text: &String| {
        parse_plan_date(text, "exit_date")
            .ok()
            .map(|day| day.to_string())
    };
    match (person.status.as_str(), &row.exit_date) {
        ("EXITED", None) if says_left => None,
        ("EXITED", None) => Some(Deferred {
            field: "employment_status",
            from: Some(person.status.clone()),
            to: rehire.map(|hire| hire.to_string()),
            route: "rehire",
        }),
        ("EXITED", Some(exit)) if read(exit) == left => None,
        ("EXITED", Some(exit)) => Some(Deferred {
            field: "exit_date",
            from: left,
            to: read(exit).or_else(|| Some(exit.clone())),
            route: "correction",
        }),
        (_, Some(exit)) => Some(Deferred {
            field: "exit_date",
            from: left,
            to: Some(exit.clone()),
            route: "exit_case",
        }),
        _ => None,
    }
}
