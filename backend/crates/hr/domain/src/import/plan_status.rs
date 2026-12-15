//! IMPORT-2 (decisions #26): the current status a file records for a new
//! person — employed, on leave of absence (with its start date and type),
//! exited, pending hire — as a setup fact. A stated status must agree with the
//! dates; a text the catalog and the operator's map do not know is a question,
//! never a guess.

use super::cells::{DateParseError, parse_import_date_checked};
use super::normalize::{known_code, leave_type_code, status_code};
use super::plan::{Decisions, ImportRow, PlanFacts, SetupLeave};

/// A refusal as `(code, field)`; the planner turns it into the plan row.
pub(super) type Refusal = (&'static str, &'static str);

const UNMAPPED: Refusal = ("status_unmapped", "employment_status");

/// The row's stated status code, `Ok(None)` when it states none.
///
/// # Errors
/// `status_unmapped` when the text maps to no status.
pub(super) fn status_of(
    row: &ImportRow,
    decisions: &Decisions,
) -> Result<Option<&'static str>, Refusal> {
    let Some(text) = row.status.as_deref() else {
        return Ok(None);
    };
    status_code(text)
        .or_else(|| {
            decisions
                .status_map
                .get(text)
                .and_then(|code| known_code("status", code))
        })
        .map(Some)
        .ok_or(UNMAPPED)
}

/// What the person comes in without, flagged for backfill: a value the file left out or nobody
/// mapped. `on_leave` is a leave recorded before go-live, the only time one comes in incomplete.
pub(super) fn backfill(
    row: &ImportRow,
    no_hire_date: bool,
    on_leave: bool,
    type_unmapped: bool,
) -> Vec<&'static str> {
    [
        (no_hire_date, "missing_hire_date"),
        (
            on_leave && row.leave_start_date.is_none(),
            "leave_start_missing",
        ),
        (
            on_leave && row.leave_type.as_deref().is_none_or(str::is_empty),
            "leave_type_missing",
        ),
        (type_unmapped, "employment_type_unmapped"),
    ]
    .into_iter()
    .filter_map(|(missing, flag)| missing.then_some(flag))
    .collect()
}

fn leave(
    row: &ImportRow,
    hire: Option<time::Date>,
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Result<SetupLeave, Refusal> {
    // Before go-live a leave the file gives no start or type for is recorded from today as
    // "other", both flagged for backfill (the planner flags them), instead of being asked first.
    let start = match row.leave_start_date.as_deref() {
        None if facts.setup => hire.map_or(facts.today, |h| h.max(facts.today)),
        None => return Err(("leave_start_required", "leave_start_date")),
        Some(raw) => match parse_import_date_checked(raw) {
            Ok(start) if hire.is_none_or(|h| start >= h) => start,
            Err(DateParseError::TwoDigitYear) => {
                return Err(("two_digit_year", "leave_start_date"));
            }
            _ => return Err(("invalid_date", "leave_start_date")),
        },
    };
    let text = row.leave_type.as_deref().unwrap_or("");
    let leave_type = (text.is_empty() && facts.setup)
        .then_some("OTHER")
        .or_else(|| leave_type_code(text))
        .or_else(|| {
            decisions
                .leave_type_map
                .get(text)
                .and_then(|code| known_code("leave_type", code))
        })
        .ok_or(("leave_type_unmapped", "leave_type"))?;
    let back = match row.leave_return_date.as_deref() {
        Some(raw) => match parse_import_date_checked(raw) {
            Ok(back) if back > start => Some(back),
            Err(DateParseError::TwoDigitYear) => {
                return Err(("two_digit_year", "leave_return_date"));
            }
            _ => return Err(("invalid_date", "leave_return_date")),
        },
        // 0264: childcare leave and maternity leave name their return date.
        None if matches!(leave_type, "CHILDCARE" | "MATERNITY") => {
            return Err(("leave_return_required", "leave_return_date"));
        }
        None => None,
    };
    Ok(SetupLeave {
        start_date: start.to_string(),
        leave_type,
        expected_return_date: back.map(|d| d.to_string()),
    })
}

/// A new person's status (and leave of absence), from the stated status and
/// the dates.
///
/// # Errors
/// A status the dates contradict, an exit without an exit date, a leave of
/// absence without its start or type, a former employee after the first
/// payroll.
pub(super) fn new_status(
    row: &ImportRow,
    (hire, exit): (Option<time::Date>, Option<time::Date>),
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
) -> Result<(&'static str, Option<SetupLeave>), Refusal> {
    const CONFLICT: Refusal = ("status_conflict", "employment_status");
    if let (Some(h), Some(e)) = (hire, exit)
        && e < h
    {
        return Err(("invalid_date", "exit_date"));
    }
    let future = hire.is_some_and(|h| h > facts.today);
    let status = match (status_of(row, decisions)?, exit) {
        // A former employee is a closed period: it cannot end without a start.
        (None | Some("EXITED"), Some(_)) if hire.is_none() => {
            return Err(("hire_date_required", "hire_date"));
        }
        (None | Some("EXITED"), Some(_)) => "EXITED",
        (Some("EXITED"), None) => return Err(("exit_date_required", "exit_date")),
        (Some(_), Some(_)) => return Err(CONFLICT),
        (None, None) if future => "PRE_HIRE",
        (None, None) => "ACTIVE",
        // A pending hire whose first day is not known yet stays pending.
        (Some("PRE_HIRE"), None) if future || hire.is_none() => "PRE_HIRE",
        (Some(status @ ("ACTIVE" | "ON_LEAVE")), None) if !future => status,
        // r3:hire-19: employed with a future hire date, answered "as a pending hire".
        (Some("ACTIVE"), None)
            if decisions
                .group_answers
                .get("status_conflict")
                .map(String::as_str)
                == Some("pre_hire") =>
        {
            "PRE_HIRE"
        }
        (Some(_), None) => return Err(CONFLICT),
    };
    if status == "EXITED" && !facts.former_load_open {
        return Err(("former_load_closed", "exit_date"));
    }
    let setup_leave = match status {
        "ON_LEAVE" => Some(leave(row, hire, facts, decisions)?),
        _ => None,
    };
    Ok((status, setup_leave))
}
