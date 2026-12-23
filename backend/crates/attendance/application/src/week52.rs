// SPDX-License-Identifier: LicenseRef-Proprietary
//! Weekly monitor policy; legal limits come from the dated register.
use serde::{Deserialize, Serialize};

use crate::own_month::OwnClock;
use console_attendance_domain::records::Mark;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

pub const WARN_HOURS_KEY: console_settings_domain::SettingKey =
    console_settings_domain::SettingKey::AttendanceWeek52WarnHours;

/// What a full-time week is held to; [`Week52Limits::for_contract`] holds a shorter contract.
#[derive(Debug, Clone, Copy)]
pub struct Week52Limits {
    pub standard_minutes: i64,
    pub danger_minutes: i64,
    pub warn_minutes: Option<i64>,
}

impl Week52Limits {
    /// The limits of a contract for `weekly` minutes: the overtime the law allows comes on top of
    /// the contract's own hours, and the warning keeps its distance below the limit.
    #[must_use]
    pub fn for_contract(self, weekly: u32) -> Self {
        let less = (self.standard_minutes - i64::from(weekly)).max(0);
        Self {
            standard_minutes: self.standard_minutes - less,
            danger_minutes: self.danger_minutes - less,
            warn_minutes: self.warn_minutes.map(|warn| warn - less),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Week52Tone {
    Ok,
    Warn,
    Danger,
    Unknown,
}

/// Exact: worked seconds against whole-minute limits, in integers.
pub fn week52_tone(input: &Week52Input, limits: Week52Limits) -> Week52Tone {
    let at = |minutes: i64| minutes.saturating_mul(60);
    let danger = at(limits.danger_minutes);
    if input.current_seconds >= danger || input.projected_seconds >= danger {
        Week52Tone::Danger
    } else {
        match limits.warn_minutes {
            Some(warn) if input.projected_seconds >= at(warn) => Week52Tone::Warn,
            Some(_) => Week52Tone::Ok,
            None => Week52Tone::Unknown,
        }
    }
}

/// A day that was worked or clocked and is in neither sum, what it lacks and what was clocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UncountedDay {
    pub date: Date,
    pub mark: Mark,
    pub clock: OwnClock,
}

/// One person's week as their own month counts it.
#[derive(Debug, Clone, Serialize)]
pub struct Week52Read {
    pub employee_id: Uuid,
    pub name: String,
    pub team: Option<String>,
    pub week_start: Date,
    pub current_minutes: i64,
    /// Worked, and the schedule and approved overtime still to come.
    pub projected_minutes: i64,
    pub recognized_minutes: Option<i64>,
    pub overtime_minutes: Option<i64>,
    /// Clocked on the uncounted days before today: in no figure above, and approved by nobody.
    pub clocked_minutes: i64,
    /// Days before today, and today once a clock-out is missing.
    pub uncounted: Vec<UncountedDay>,
    pub tone: Week52Tone,
    pub acknowledged_at: Option<OffsetDateTime>,
}

pub fn validate_week52_start(week_start: Date) -> Result<Date, crate::AttendanceApplicationError> {
    // The week's end must be a date too.
    let ends = week_start.checked_add(time::Duration::days(7));
    if week_start.weekday() == time::Weekday::Monday && ends.is_some() {
        Ok(week_start)
    } else {
        Err(crate::AttendanceApplicationError::InvalidWeekStart)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcknowledgeWeek52 {
    pub employee_id: Uuid,
    pub week_start: Date,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Week52Input {
    pub employee_id: Uuid,
    pub week_start: Date,
    pub current_seconds: i64,
    pub projected_seconds: i64,
    pub acknowledged_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Week52AcknowledgementRead {
    pub employee_id: Uuid,
    pub week_start: Date,
    pub acknowledged_at: OffsetDateTime,
}
