// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a day shows that was clocked after the close of its month.

use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

/// A day clocked after a close that no record has taken in: it has none, or the clock runs past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AfterClose {
    /// Money may be due even to someone with fixed monthly pay: the clock runs past the schedule by
    /// more than the minutes the company takes notice of, or has night or holiday minutes inside
    /// it, or it is not known what was worked, or the record says something else.
    pub owed: bool,
    /// When the last of its clock events was stored: what a decision about the day was made on.
    #[serde(with = "time::serde::rfc3339")]
    pub clocked_at: OffsetDateTime,
    /// The record it runs past, if that can stay: a clock-in alone holds no hours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<Uuid>,
    /// Clocked outside that record, so not counted while it stays as it is. None while a clock-out
    /// is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out_minutes: Option<u32>,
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
