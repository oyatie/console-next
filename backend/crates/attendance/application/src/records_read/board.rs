// SPDX-License-Identifier: LicenseRef-Proprietary
//! One day of everybody in scope, by workplace and department.
use console_attendance_domain::close::MonthState;
use console_attendance_domain::records::Mark;
use serde::Serialize;
use time::Date;
use uuid::Uuid;

use super::{DayRead, MarkCounts, iso_date};

#[derive(Debug, Clone, Serialize)]
pub struct BoardRow {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub name: String,
    /// The reader's own row, which somebody else records.
    pub own: bool,
    /// The reader's own row, which nobody else may record, so the reader does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub own_alone: bool,
    pub day: DayRead,
    /// Whether this person's day takes writes (see [`super::GridRow::month_state`]).
    pub month_state: MonthState,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoardGroup {
    pub workplace_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    /// Workplace › department path.
    pub name: String,
    pub people: i64,
    /// People without a mark who are not on a day off.
    pub normal: i64,
    pub no_schedule: i64,
    /// People on a day off: a rest day or approved annual leave, with nothing recorded.
    pub rest: i64,
    pub marks: MarkCounts,
    /// Issue rows first; clean rows only when the group is opened.
    pub rows: Vec<BoardRow>,
    pub hidden: i64,
    /// Of the hidden: at work, and with nothing recorded on a day that is not over.
    pub clocked_in: i64,
    pub waiting: i64,
    /// People on a leave of absence with nothing recorded: left out of the head count and of every part.
    pub on_leave: i64,
}

/// The day's partition (G8): every person in scope lands in exactly one part, except a person on a leave of
/// absence with nothing recorded, who is not an attendance subject that day and is counted in `on_leave` alone.
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct Ledger {
    pub people: i64,
    pub no_schedule: i64,
    pub rest: i64,
    pub no_record: i64,
    pub missing_out: i64,
    pub absent: i64,
    pub outside: i64,
    pub trip: i64,
    pub late_or_early: i64,
    pub normal: i64,
    /// Not over yet for the person: at work, or nothing recorded on a day that is not over.
    pub pending: i64,
    /// Those of `pending` who have clocked in.
    pub clocked_in: i64,
    pub on_leave: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IssueGroup {
    pub kind: Mark,
    pub count: i64,
    #[serde(with = "iso_date")]
    pub earliest_date: Date,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayBoard {
    #[serde(with = "iso_date")]
    pub date: Date,
    /// The day is over (KST), so it is judged.
    pub judged: bool,
    pub ledger: Ledger,
    pub marks: MarkCounts,
    /// Counts for the authorized day scope, before row filters and pagination.
    pub issue_groups: Vec<IssueGroup>,
    pub next_cursor: Option<Uuid>,
    pub groups: Vec<BoardGroup>,
}
