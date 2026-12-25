// SPDX-License-Identifier: LicenseRef-Proprietary
//! One month of the signed-in person's own attendance, evaluated as the manager's month board
//! evaluates it. Like the other self-service projections it names nobody: not who recorded or
//! decided anything, nor the reader's own directory facts.

use console_attendance_domain::records::{Declared, EntryKind, HalfLeave, Mark, OffWork};
use console_attendance_domain::schedule::Window;
use serde::Serialize;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::Week52Tone;
use crate::records_read::PlanRead;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

/// What was recorded for a day.
#[derive(Debug, Clone, Serialize)]
pub struct OwnEntry {
    pub kind: EntryKind,
    pub segments: Vec<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared: Option<Declared>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub break_minutes: Option<u16>,
}

/// Clock-ins and clock-outs that no record of the day has taken in: the first in and the last out,
/// in minutes of the work date. No `out_minutes`: not clocked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct OwnClock {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_minutes: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out_minutes: Option<u16>,
    /// Each clock-in to its clock-out, added up with nothing taken out for breaks: what was
    /// clocked, never what was recognised.
    #[serde(skip_serializing_if = "is_zero")]
    pub clocked_minutes: u32,
    /// The clock-in still open, when it is not the first of the date: a shift of its own.
    #[serde(skip)]
    pub again_minutes: Option<u16>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero(minutes: &u32) -> bool {
    *minutes == 0
}

/// A clocked day that no closed record holds, with what payroll needs to ask about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LateDay {
    pub clock: OwnClock,
    /// When the last of its clock events was stored.
    pub stored_at: OffsetDateTime,
    /// Money may be due for it even to someone with fixed monthly pay: the clock runs past the
    /// schedule by more than the minutes the company takes notice of, or has night or holiday
    /// minutes inside it, or it is not known what was worked, or the record says something else.
    pub owed: bool,
    /// A record made since holds the day, which HR no longer has to do anything about.
    pub recorded: bool,
}

/// Where the person's latest clock record leaves them while it is not a clock-out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenShift {
    /// The date of the clock-in, also after midnight.
    pub work_date: Date,
    /// It is more than four hours past the planned end of the shift.
    pub missing_out: bool,
    /// The clock-in is so long ago that a clock-out needs the person's word that they leave only now.
    pub over: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OwnMonthDay {
    #[serde(with = "iso_date")]
    pub date: Date,
    pub plan: PlanRead,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<OwnEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock: Option<OwnClock>,
    /// Clocked in and not out, and more than four hours past the planned end of the shift.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub missing_out: bool,
    /// The clock times came after the month was closed, and no record holds them yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub after_close: bool,
    /// Recognised minutes; absent without a record, and while a record cannot be counted yet
    /// (no clock-out, or clock times on a day with no schedule).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worked_minutes: Option<u32>,
    /// Still to come today or later: the schedule and the overtime approved for it.
    pub expected_minutes: u32,
    /// Worked outside the schedule and approved.
    pub approved_minutes: u32,
    /// Approved for today or later and not worked yet.
    pub planned_overtime_minutes: u32,
    /// Worked outside the schedule with no decision yet.
    pub waiting_minutes: u32,
    pub marks: Vec<Mark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off_work: Option<OffWork>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub half_leave: Vec<HalfLeave>,
}

/// A Monday-to-Sunday week touching the month.
#[derive(Debug, Clone, Serialize)]
pub struct OwnMonthWeek {
    #[serde(with = "iso_date")]
    pub week_start: Date,
    pub worked_minutes: u32,
    /// Worked plus still expected.
    pub projected_minutes: u32,
    /// Past these a week's work is overtime: a part-time contract's weekly minutes, else 40 hours.
    pub standard_minutes: u32,
    /// The statutory weekly maximum in force; absent when the register holds none for the date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_minutes: Option<i64>,
    /// Days worked or clocked whose minutes are in neither sum yet. While there are any, `tone`
    /// never says the week is safe.
    pub uncounted_days: u32,
    /// Clocked on the uncounted days before today, in neither sum: enough of it for the warning
    /// makes `tone` warn.
    #[serde(skip_serializing_if = "is_zero")]
    pub clocked_minutes: u32,
    pub tone: Week52Tone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OwnOvertimeStatus {
    /// Worked, and nobody has decided it.
    Waiting,
    Approved,
    /// Refused before the work.
    Rejected,
    /// Decided after the work to have been no work.
    NotWork,
}

#[derive(Debug, Clone, Serialize)]
pub struct OwnOvertime {
    #[serde(with = "iso_date")]
    pub date: Date,
    pub status: OwnOvertimeStatus,
    /// Absent for hours recorded without clock times.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_minutes: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_minutes: Option<u16>,
    pub minutes: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub decided_at: Option<OffsetDateTime>,
}

/// A record someone corrected or removed.
#[derive(Debug, Clone, Serialize)]
pub struct OwnCorrection {
    #[serde(with = "iso_date")]
    pub date: Date,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<OwnEntry>,
    /// Absent when the record was removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<OwnEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub corrected_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize)]
pub struct OwnAttendanceMonth {
    /// Internal audit subject; never serialized in the self-service projection.
    #[serde(skip)]
    pub employee_id: Option<Uuid>,
    pub month: String,
    /// Every day of `weeks` the person was placed on; none for an account with no placed record.
    pub days: Vec<OwnMonthDay>,
    pub weeks: Vec<OwnMonthWeek>,
    /// The month's overtime: what still waits, then the decisions, newest first.
    pub overtime: Vec<OwnOvertime>,
    pub corrections: Vec<OwnCorrection>,
}
