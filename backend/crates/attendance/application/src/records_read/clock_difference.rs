// SPDX-License-Identifier: LicenseRef-Proprietary
//! What was clocked on a day and what its record says differ, and what HR decided about it.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// What was clocked on the day and what its record says differ. Given for a day clocked after a close
/// that no record has taken in: it has none, or one that leaves minutes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ClockDifference {
    /// Pay may change: the record leaves out more minutes than the company took notice of when the
    /// month was closed, or there is none and fixed monthly pay does not hold the day. It holds only
    /// a day that was clocked as scheduled: neither outside the schedule nor short of it by more than
    /// those minutes, and with no night or holiday minutes. Beside half a day of leave that is the
    /// other half. A whole day of leave it does not hold. An early arrival is due only where it was
    /// approved.
    pub owed: bool,
    /// When the last of its clock events was stored: what a decision about the day was made on.
    #[serde(with = "time::serde::rfc3339")]
    pub clocked_at: OffsetDateTime,
    /// The record that leaves minutes out, if it can stay: a clock-in alone holds no hours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<Uuid>,
    /// Clocked and in no pay: outside that record, while it stays as it is. Without one, what fixed
    /// monthly pay does not hold of the day: it holds the schedule, or half of it beside half a day of
    /// leave. Breaks are left out. Where the last clock-in or clock-out is missing, only the stretches
    /// before it; none when there are none, and where monthly pay holds a day without a schedule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out_minutes: Option<u32>,
    /// The last clock-in or clock-out is missing and the record does not answer for it, so nobody
    /// knows what comes on top of `left_out_minutes`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub time_missing: bool,
    /// Planned and not clocked, away in between included and leave left out, where no record can stay. None within the
    /// minutes the company takes notice of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_minutes: Option<u32>,
}

/// Which of these days a list is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockDifferenceFilter {
    Owed,
    AsScheduled,
}

impl ClockDifferenceFilter {
    pub fn takes(self, late: ClockDifference) -> bool {
        late.owed == (self == Self::Owed)
    }
}

/// What the payroll locks are for that alone leave days of a month out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PayrollLock {
    /// The whole company's payroll of the whole month.
    pub whole_month: bool,
    /// The pay groups they are for; none where one is not named to everybody.
    pub pay_groups: Vec<String>,
}

/// HR's decision that the record of a day stays as it is beside what was clocked after the close.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeptRecord {
    pub by_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub clocked_at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out_minutes: Option<u32>,
    /// As on [`ClockDifference`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub time_missing: bool,
}
