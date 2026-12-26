// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a day shows that was clocked after the close of its month.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// A day clocked after a close that no record has taken in: it has none, or one that leaves minutes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AfterClose {
    /// Pay may change: the clock runs past the record, or there is none and fixed monthly pay does
    /// not hold the day. It holds only a day without leave that was clocked as scheduled: neither
    /// past the schedule nor short of it by more than the minutes the company takes notice of, and
    /// with no night or holiday minutes. Minutes before the planned start or the record are due only
    /// where they were approved.
    pub owed: bool,
    /// When the last of its clock events was stored: what a decision about the day was made on.
    #[serde(with = "time::serde::rfc3339")]
    pub clocked_at: OffsetDateTime,
    /// The record that leaves minutes out, if it can stay: a clock-in alone holds no hours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<Uuid>,
    /// Clocked outside that record, so not counted while it stays as it is, or without one outside
    /// the schedule. None while a clock-in or a clock-out is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out_minutes: Option<u32>,
    /// Planned and not clocked, away in between included, where no record can stay. None within the
    /// minutes the company takes notice of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_minutes: Option<u32>,
}

/// Which of these days a list is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AfterCloseFilter {
    Owed,
    AsScheduled,
}

impl AfterCloseFilter {
    pub fn takes(self, late: AfterClose) -> bool {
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
}
