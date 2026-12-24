// SPDX-License-Identifier: LicenseRef-Proprietary
//! The contract and probation ends and the leave of absence a row gives. An import records them
//! for a new person only; one that differs from the record of a person on file is held.

use super::normalize::{known_code, leave_type_code};
use super::plan::{Decisions, Deferred, ImportRow, OnFile};
use super::plan_cells_id::parse_plan_date;
use super::plan_status::Refusal;

/// The row's contract end and probation end as typed dates, none before the hire date.
pub(super) fn ends(
    row: &ImportRow,
    hire: Option<time::Date>,
) -> Result<[Option<String>; 2], Refusal> {
    let mut ends = [None, None];
    for (slot, (field, raw)) in ends.iter_mut().zip([
        ("contract_end_date", &row.contract_end_date),
        ("probation_end_date", &row.probation_end_date),
    ]) {
        let Some(raw) = raw else { continue };
        let date = parse_plan_date(raw, field)?;
        if hire.is_some_and(|hire| date < hire) {
            return Err(("invalid_date", field));
        }
        *slot = Some(date.to_string());
    }
    Ok(ends)
}

/// The end dates that differ from the record, each named for the act that changes it.
pub(super) fn end_changes(
    row: &ImportRow,
    person: &OnFile,
    hire: Option<time::Date>,
) -> Result<Vec<Deferred>, Refusal> {
    let [contract, probation] = ends(row, hire)?;
    Ok([
        (
            "contract_end_date",
            &person.contract_end_date,
            contract,
            "lifecycle",
        ),
        (
            "probation_end_date",
            &person.probation_end_date,
            probation,
            "correction",
        ),
    ]
    .into_iter()
    .filter(|(_, from, to, _)| to.is_some() && *from != to)
    .map(|(field, from, to, route)| Deferred {
        field,
        from: from.clone(),
        to,
        route,
    })
    .collect())
}

/// The leave cells of a row that differ from the leave on record, each named for a leave order.
pub(super) fn leave_changes(
    row: &ImportRow,
    person: &OnFile,
    decisions: &Decisions,
) -> Result<Vec<Deferred>, Refusal> {
    let date = |field, raw: &Option<String>| {
        raw.as_deref()
            .map(|raw| parse_plan_date(raw, field).map(|day| day.to_string()))
            .transpose()
    };
    let start = date("leave_start_date", &row.leave_start_date)?;
    let back = date("leave_return_date", &row.leave_return_date)?;
    let kind = (row.leave_type.as_deref())
        .map(|text| leave_type(text, decisions).unwrap_or(text).to_owned());
    // A leave that ended is compared only with the same leave: another start is a new one.
    let on_file = person
        .leave
        .as_ref()
        .filter(|leave| person.status == "ON_LEAVE" || start.as_ref() == Some(&leave.start_date));
    let recorded = |read: fn(&super::plan::LeaveOnFile) -> Option<String>| on_file.and_then(read);
    Ok([
        (
            "leave_start_date",
            recorded(|leave| Some(leave.start_date.clone())),
            start,
        ),
        (
            "leave_type",
            recorded(|leave| leave.leave_type.clone()),
            kind,
        ),
        (
            "leave_return_date",
            recorded(|leave| leave.expected_return_date.clone()),
            back,
        ),
    ]
    .into_iter()
    .filter(|(_, from, to)| to.is_some() && from != to)
    .map(|(field, from, to)| Deferred {
        field,
        from,
        to,
        route: "leave",
    })
    .collect())
}

/// The leave cells of a new person who is not on leave: none is recorded without that status.
pub(super) fn leave_without_status(
    row: &ImportRow,
    status: &str,
    decisions: &Decisions,
) -> Vec<Deferred> {
    let day = |raw: &str, field| parse_plan_date(raw, field).ok().map(|day| day.to_string());
    let route = if status == "EXITED" {
        "former"
    } else {
        "leave"
    };
    [
        ("leave_start_date", &row.leave_start_date),
        ("leave_type", &row.leave_type),
        ("leave_return_date", &row.leave_return_date),
    ]
    .into_iter()
    .filter_map(|(field, cell)| {
        let text = cell.as_deref().filter(|_| status != "ON_LEAVE")?;
        let read = match field {
            "leave_type" => leave_type(text, decisions).map(ToOwned::to_owned),
            _ => day(text, field),
        };
        Some(Deferred {
            field,
            from: None,
            to: Some(read.unwrap_or_else(|| text.to_owned())),
            route,
        })
    })
    .collect()
}

fn leave_type(text: &str, decisions: &Decisions) -> Option<&'static str> {
    leave_type_code(text).or_else(|| known_code("leave_type", decisions.leave_type_map.get(text)?))
}
