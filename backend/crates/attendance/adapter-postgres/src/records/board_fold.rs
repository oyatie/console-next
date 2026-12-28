// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whom a group of the day board names, and whom it folds into a line that says how many.

use console_attendance_application::records_read::{BoardGroup, BoardRow, DayRead};

use super::board_ledger::Counted;
use super::{BoardQuery, RECORDS_PAGE_LIMIT};

/// The people a group folds, none of them with a mark, by why there is nothing to do for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folded {
    ClockedIn,
    /// Nothing recorded yet today.
    Waiting,
    Others,
}

/// Up to one page of people the day names each of them; above it, only who has something to act on.
pub(super) const fn names_everybody(people: usize) -> bool {
    people <= RECORDS_PAGE_LIMIT
}

/// The line somebody without anything to act on is folded into.
pub(super) fn folds_into(
    day: &DayRead,
    counted: Counted,
    today: bool,
    q: &BoardQuery,
) -> Option<Folded> {
    // Who has no schedule needs one, also before the company started, when no mark says so.
    if !day.marks.is_empty() || counted == Counted::Unscheduled && !q.issues_only {
        return None;
    }
    Some(match counted {
        Counted::ClockedIn => Folded::ClockedIn,
        // A past day that owes nothing lies before the company started.
        Counted::Waiting if today => Folded::Waiting,
        _ => Folded::Others,
    })
}

/// Lists the row in its group, or counts it in the line it is folded into.
pub(super) fn place(
    g: &mut BoardGroup,
    row: BoardRow,
    folded: Option<Folded>,
    everybody: bool,
    q: &BoardQuery,
) {
    let opened = q.unit_id.is_some() && q.unit_id == g.unit_id;
    let listed = match q.folded {
        Some(part) => folded == Some(part),
        None => folded.is_none() || everybody && !q.issues_only || opened,
    };
    if listed {
        g.rows.push(row);
    } else if let Some(part) = folded {
        g.hidden += 1;
        g.clocked_in += i64::from(part == Folded::ClockedIn);
        g.waiting += i64::from(part == Folded::Waiting);
    }
}
