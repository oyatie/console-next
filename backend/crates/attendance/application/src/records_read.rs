//! Attendance records (ATT S2) read models: the day board (A1), the month grid (A3),
//! one person's month (A7), the save preview and receipt.

use console_attendance_domain::close::MonthState;
use console_attendance_domain::records::{
    Declared, EntryKind, HalfLeave, Mark, OffWork, Recognition, RecognitionInterval,
};
use console_attendance_domain::schedule::{DayKind, Window};
use serde::Serialize;
use std::collections::BTreeMap;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::own_month::OwnClock;
use crate::schedule::ShiftRead;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

mod clock_difference;
mod save;
pub use clock_difference::{ClockDifference, ClockDifferenceFilter, KeptRecord, PayrollLock};
pub use save::{AdjustmentKind, CellPreview, Conflict, SaveAdjustment, SavePreview, SaveReceipt};

#[derive(Debug, Clone, Serialize)]
pub struct PlanRead {
    pub kind: DayKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift: Option<ShiftRead>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holiday_name: Option<String>,
    pub holiday_work: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EntryRead {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub kind: EntryKind,
    pub segments: Vec<Window>,
    /// Hours recorded without clock times, as typed (`kind` DECLARED only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared: Option<Declared>,
    /// The break a save added to clock times on a day with no work schedule. The times stay as
    /// entered; the break applies only while the day has no schedule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub break_minutes: Option<u16>,
    pub source: String,
    pub evidence_kind: String,
    pub reason: Option<String>,
    pub supersedes_id: Option<Uuid>,
    pub undone: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub created_by_name: String,
}

#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct RecognitionRead {
    pub recorded: u32,
    pub recognised: u32,
    pub regular: u32,
    pub outside_scheduled: u32,
    pub prior_approved: u32,
    pub post_approved: u32,
    pub excess_open: u32,
    pub not_work: u32,
    pub over_cap: bool,
    /// Deprecated N-1 alias: prior_approved + post_approved.
    pub approved: u32,
    /// Deprecated N-1: paid early excess, awaiting disposition.
    pub early_unrecognised: u32,
    /// Deprecated N-1: paid late excess, awaiting disposition.
    pub late_unrecognised: u32,
    pub late_in: u32,
    pub early_out: u32,
    pub away: u32,
    pub approval_unused: u32,
}

impl From<Recognition> for RecognitionRead {
    fn from(r: Recognition) -> Self {
        Self {
            recorded: r.recorded,
            recognised: r.recognised,
            regular: r.regular,
            outside_scheduled: r.outside_scheduled,
            prior_approved: r.prior_approved,
            post_approved: r.post_approved,
            excess_open: r.excess_open,
            not_work: r.not_work,
            over_cap: r.over_cap,
            approved: r.approved,
            early_unrecognised: r.early_unrecognised,
            late_unrecognised: r.late_unrecognised,
            late_in: r.late_in,
            early_out: r.early_out,
            away: r.away,
            approval_unused: r.approval_unused,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
pub struct PlannedVsActualRead {
    pub scheduled_minutes: u32,
    pub actual_worked_minutes: u32,
    pub overtime_minutes: u32,
    pub night_minutes: u32,
    pub holiday_minutes: u32,
    pub variance_minutes: i32,
    pub source_provenance: String,
    /// Every bucket by its key, zeros included.
    pub buckets: BTreeMap<&'static str, u32>,
}

/// One person-day in full (board rows, the day sheet, the person card).
#[derive(Debug, Clone, Serialize)]
pub struct DayRead {
    #[serde(with = "iso_date")]
    pub date: Date,
    pub plan: PlanRead,
    pub entry: Option<EntryRead>,
    pub recognition: RecognitionRead,
    pub intervals: Vec<RecognitionInterval>,
    pub marks: Vec<Mark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned_vs_actual: Option<PlannedVsActualRead>,
    /// Set when the person was off work by right on the day, so no record is owed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_work: Option<OffWork>,
    /// The halves of the day taken as approved leave: no late arrival or early leave is counted for them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub half_leave: Vec<HalfLeave>,
    /// Clock events no record of the day has taken in, or that HR kept the record beside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock: Option<OwnClock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_difference: Option<ClockDifference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<KeptRecord>,
    /// On the person's month: whether the day takes writes, by the workplace they have on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month_state: Option<MonthState>,
    /// On the person's month: the time worked in the day's week on days this reader may not see.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_elsewhere_minutes: Option<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct MarkCounts {
    pub blocking: i64,
    pub decision: i64,
    pub info: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoardRow {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub name: String,
    pub own: bool,
    pub day: DayRead,
    /// Whether this person's day takes writes (see [`GridRow::month_state`]).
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

/// A grid cell: what the monthly work sheet draws; the full day is one read away.
#[derive(Debug, Clone, Serialize)]
pub struct GridCell {
    #[serde(with = "iso_date")]
    pub date: Date,
    pub plan_kind: DayKind,
    /// The hours the day is scheduled for, breaks included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift: Option<Window>,
    /// The name its rotation gives those hours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_kind: Option<EntryKind>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared: Option<Declared>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub break_minutes: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub recognised: u32,
    pub unrecognised: u32,
    pub not_worked: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    /// Set when the person was off work by right on the day, so no record is owed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_work: Option<OffWork>,
    /// The halves of the day taken as approved leave: no late arrival or early leave is counted for them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub half_leave: Vec<HalfLeave>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_difference: Option<ClockDifference>,
    /// Clocked, with no record that holds the times: only somebody who looks at them may record it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clocked: bool,
    /// Whether the day takes writes, by the workplace of that day: set only where it differs from
    /// the row's, after a move in mid-month.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month_state: Option<MonthState>,
}

#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct GridTotals {
    /// Recognised total.
    pub recognised: u32,
    pub outside_scheduled: u32,
    /// Deprecated N-1: approved classification, never the pay gate.
    pub approved: u32,
    /// Deprecated N-1: paid open excess, awaiting disposition.
    pub unrecognised: u32,
    /// Not worked.
    pub not_worked: u32,
    /// Exact integer-minute planned-vs-actual totals across the month.
    pub planned_minutes: u32,
    pub overtime_minutes: u32,
    pub night_minutes: u32,
    pub holiday_minutes: u32,
    pub variance_minutes: i32,
    /// Unresolved ▲ / ◆.
    pub blocking: i64,
    pub decision: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GridRow {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub name: String,
    pub unit_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    pub own: bool,
    pub cells: Vec<GridCell>,
    pub totals: GridTotals,
    /// Whether this person's month takes writes: closed, or reopened by an
    /// approved period unlock until it re-locks.
    pub month_state: MonthState,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct MonthGridSummary {
    pub scheduled_days: i64,
    pub weekday_holidays: i64,
    pub scheduled_minutes: i64,
    pub recognised_minutes: i64,
    pub variance_minutes: i64,
    pub outside_minutes: i64,
    pub overtime_minutes: i64,
    pub night_minutes: i64,
    pub holiday_minutes: i64,
    pub unapproved_minutes: i64,
    pub blocking_count: i64,
    pub decision_count: i64,
    pub issue_people_count: i64,
    pub overtime_people_count: i64,
    /// Everyone the filters reach, not this page alone, clocked after a close with money that may be
    /// due, and those days.
    pub clock_difference_people: i64,
    pub clock_difference_days: i64,
    /// The other days clocked after a close: as scheduled, or as recorded.
    pub clock_difference_as_scheduled_days: i64,
    /// [`ClockDifference::left_out_minutes`] of all days clocked after a close: also where a decision is
    /// due, and where HR kept the record.
    pub clock_difference_unpaid_minutes: i64,
    /// Payroll locks in force alone leave some of them out: their attendance has no close.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_difference_payroll_lock: Option<PayrollLock>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonthGrid {
    pub month: String,
    pub rows: Vec<GridRow>,
    pub people_total: i64,
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_pattern_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<MonthGridSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PersonMonth {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub name: String,
    pub month: String,
    pub days: Vec<DayRead>,
    /// Every entry of the month, newest first (source · history).
    pub history: Vec<HistoryRow>,
    pub totals: GridTotals,
    /// The month is not closed, or reopened: the numbers are provisional.
    pub provisional: bool,
    pub month_state: MonthState,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryRow {
    #[serde(with = "iso_date")]
    pub date: Date,
    pub entry: EntryRead,
}
