// SPDX-License-Identifier: LicenseRef-Proprietary
//! Weekly monitor policy; legal limits come from the dated register.
use serde::{Deserialize, Serialize};

use crate::Week52Input;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

pub const WARN_HOURS_KEY: console_settings_domain::SettingKey =
    console_settings_domain::SettingKey::AttendanceWeek52WarnHours;

#[derive(Debug, Clone, Copy)]
pub struct Week52Limits {
    pub danger_hours: i64,
    pub warn_hours: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Week52Tone {
    Ok,
    Warn,
    Danger,
    Unknown,
}

/// Exact: worked seconds against whole-hour limits, in integers.
pub fn week52_tone(input: &Week52Input, limits: Week52Limits) -> Week52Tone {
    let at = |hours: i64| hours.saturating_mul(3600);
    let danger = at(limits.danger_hours);
    if input.current_seconds >= danger || input.projected_seconds >= danger {
        Week52Tone::Danger
    } else {
        match limits.warn_hours {
            Some(warn) if input.projected_seconds >= at(warn) => Week52Tone::Warn,
            Some(_) => Week52Tone::Ok,
            None => Week52Tone::Unknown,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Week52Read {
    pub employee_id: Uuid,
    pub name: String,
    pub team: Option<String>,
    pub week_start: Date,
    /// Whole minutes, rounded down from worked seconds (display only).
    pub current_minutes: i64,
    pub projected_minutes: i64,
    pub recognized_minutes: Option<i64>,
    pub overtime_minutes: Option<i64>,
    pub tone: Week52Tone,
    pub acknowledged_at: Option<OffsetDateTime>,
}

pub fn validate_week52_start(week_start: Date) -> Result<Date, crate::AttendanceApplicationError> {
    if week_start.weekday() == time::Weekday::Monday {
        Ok(week_start)
    } else {
        Err(crate::AttendanceApplicationError::InvalidWeekStart)
    }
}
