// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employee Retirement Benefit Security Act §4① proviso: workers whose 4-week
//! average weekly contractual working hours are less than the statutory
//! threshold (15 hours/week = 900 minutes/week) are excluded from statutory
//! severance eligibility. All comparisons use exact integer minutes (zero
//! floating point).

use console_kernel_core::KernelError;
use time::{Date, Duration};

pub const MINUTES_PER_HOUR: i64 = 60;
pub const FOUR_WEEK_WINDOW: usize = 4;

/// Exact integer-minute evaluation over one or more 4-week rolling blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FourWeekHoursEvaluation {
    /// Threshold expressed in integer minutes per week (e.g. 15 * 60 = 900).
    pub min_weekly_minutes: i64,
    /// Number of rolling windows evaluated (1 when fewer than 4 weeks supplied).
    pub windows_evaluated: usize,
    /// Number of rolling windows meeting `sum >= weeks * min_weekly_minutes`.
    pub eligible_windows: usize,
    /// Number of rolling windows strictly below `weeks * min_weekly_minutes`.
    pub ineligible_windows: usize,
    /// Total minutes in the most recent window (up to 4 weeks).
    pub latest_window_total_minutes: i64,
    /// Number of weeks in the most recent window (1..=4).
    pub latest_window_weeks: usize,
    /// True when the latest 4-week rolling average meets or exceeds the threshold.
    pub latest_window_eligible: bool,
    /// True when every evaluated 4-week rolling window meets the threshold.
    pub all_windows_eligible: bool,
    /// Qualifying calendar days counted in backward 4-week (28-day) blocks from
    /// the end of the sequence, per statutory 4-week averaging practice.
    pub qualifying_days: i64,
}

/// Converts a positive statutory weekly-hour threshold into exact minutes.
pub fn min_weekly_minutes(min_weekly_hours: i64) -> Result<i64, KernelError> {
    if min_weekly_hours <= 0 {
        return Err(KernelError::validation(
            "minimum weekly hours threshold must be positive",
        ));
    }
    min_weekly_hours
        .checked_mul(MINUTES_PER_HOUR)
        .ok_or_else(|| KernelError::validation("minimum weekly minutes overflow"))
}

/// Exact integer-minute check for a single constant contractual weekly schedule.
pub fn meets_weekly_minutes_threshold(
    weekly_minutes: i64,
    min_weekly_hours: i64,
) -> Result<bool, KernelError> {
    if weekly_minutes < 0 {
        return Err(KernelError::validation(
            "weekly scheduled minutes must be non-negative",
        ));
    }
    let threshold = min_weekly_minutes(min_weekly_hours)?;
    Ok(weekly_minutes >= threshold)
}

/// Evaluates whether a slice of weekly scheduled minutes (1..=4 weeks) meets
/// the statutory weekly average threshold via exact cross-multiplication:
/// `sum(minutes) >= weeks * (min_weekly_hours * 60)`.
pub fn window_meets_weekly_threshold(
    window_minutes: &[i64],
    min_weekly_hours: i64,
) -> Result<bool, KernelError> {
    if window_minutes.is_empty() {
        return Err(KernelError::validation(
            "weekly minutes window must not be empty",
        ));
    }
    let threshold = i128::from(min_weekly_minutes(min_weekly_hours)?);
    let total = sum_non_negative_minutes(window_minutes)?;
    let required = threshold
        .checked_mul(i128::try_from(window_minutes.len()).unwrap_or(i128::MAX))
        .ok_or_else(|| KernelError::validation("weekly minutes threshold overflow"))?;
    Ok(total >= required)
}

/// Evaluates a chronological series of weekly contractual minutes using exact
/// integer-minute 4-week rolling blocks and backward 28-day qualifying blocks.
pub fn evaluate_four_week_weekly_minutes(
    weekly_minutes: &[i64],
    min_weekly_hours: i64,
) -> Result<FourWeekHoursEvaluation, KernelError> {
    if weekly_minutes.is_empty() {
        return Err(KernelError::validation(
            "at least one weekly scheduled minutes entry is required",
        ));
    }
    let threshold = min_weekly_minutes(min_weekly_hours)?;
    let threshold_wide = i128::from(threshold);
    for &minutes in weekly_minutes {
        if minutes < 0 {
            return Err(KernelError::validation(
                "weekly scheduled minutes must be non-negative",
            ));
        }
    }

    let mut windows_evaluated = 0usize;
    let mut eligible_windows = 0usize;
    let mut ineligible_windows = 0usize;
    let mut latest_total_wide = 0i128;
    let mut latest_weeks = 0usize;
    let mut latest_eligible = false;

    if weekly_minutes.len() < FOUR_WEEK_WINDOW {
        let total = sum_non_negative_minutes(weekly_minutes)?;
        let weeks = weekly_minutes.len();
        let required = threshold_wide * i128::try_from(weeks).unwrap_or(0);
        let ok = total >= required;
        windows_evaluated = 1;
        if ok {
            eligible_windows = 1;
        } else {
            ineligible_windows = 1;
        }
        latest_total_wide = total;
        latest_weeks = weeks;
        latest_eligible = ok;
    } else {
        let required = threshold_wide * i128::try_from(FOUR_WEEK_WINDOW).unwrap_or(4);
        for window in weekly_minutes.windows(FOUR_WEEK_WINDOW) {
            let total = sum_non_negative_minutes(window)?;
            let ok = total >= required;
            windows_evaluated += 1;
            if ok {
                eligible_windows += 1;
            } else {
                ineligible_windows += 1;
            }
            latest_total_wide = total;
            latest_weeks = FOUR_WEEK_WINDOW;
            latest_eligible = ok;
        }
    }

    let qualifying_days = backward_four_week_qualifying_days(weekly_minutes, threshold_wide)?;
    let latest_window_total_minutes = i64::try_from(latest_total_wide)
        .map_err(|_| KernelError::validation("four-week total minutes overflow"))?;

    Ok(FourWeekHoursEvaluation {
        min_weekly_minutes: threshold,
        windows_evaluated,
        eligible_windows,
        ineligible_windows,
        latest_window_total_minutes,
        latest_window_weeks: latest_weeks,
        latest_window_eligible: latest_eligible,
        all_windows_eligible: ineligible_windows == 0,
        qualifying_days,
    })
}

/// Samples the 4-week contractual schedule timeline ending on `exit_date` from
/// effective-dated `(start_date, end_date, weekly_minutes)` spans.
pub fn sample_four_week_contract_minutes(
    contracts: &[(Date, Option<Date>, i64)],
    exit_date: Date,
) -> Vec<i64> {
    if contracts.is_empty() {
        return Vec::new();
    }
    let mut sampled = Vec::with_capacity(FOUR_WEEK_WINDOW);
    for back in (0..FOUR_WEEK_WINDOW).rev() {
        let week_end = exit_date - Duration::days(i64::try_from(back * 7).unwrap_or(0));
        let active = contracts
            .iter()
            .rev()
            .find(|(start, end, _)| *start <= week_end && end.is_none_or(|e| week_end <= e))
            .or_else(|| {
                contracts
                    .iter()
                    .rev()
                    .find(|(start, _, _)| *start <= week_end)
            });
        if let Some((_, _, minutes)) = active {
            sampled.push(*minutes);
        }
    }
    if sampled.is_empty()
        && let Some((_, _, minutes)) = contracts.last()
    {
        sampled.push(*minutes);
    }
    sampled
}

fn sum_non_negative_minutes(values: &[i64]) -> Result<i128, KernelError> {
    let mut total = 0i128;
    for &minutes in values {
        if minutes < 0 {
            return Err(KernelError::validation(
                "weekly scheduled minutes must be non-negative",
            ));
        }
        total = total
            .checked_add(i128::from(minutes))
            .ok_or_else(|| KernelError::validation("weekly minutes sum overflow"))?;
    }
    Ok(total)
}

fn backward_four_week_qualifying_days(
    weekly_minutes: &[i64],
    threshold_wide: i128,
) -> Result<i64, KernelError> {
    let mut end = weekly_minutes.len();
    let mut qualifying_days = 0i64;
    while end > 0 {
        let start = end.saturating_sub(FOUR_WEEK_WINDOW);
        let block = &weekly_minutes[start..end];
        let weeks = i64::try_from(block.len())
            .map_err(|_| KernelError::validation("block length overflow"))?;
        let total = sum_non_negative_minutes(block)?;
        if total >= threshold_wide * i128::from(weeks) {
            qualifying_days = qualifying_days
                .checked_add(weeks * 7)
                .ok_or_else(|| KernelError::validation("qualifying days overflow"))?;
        }
        end = start;
    }
    Ok(qualifying_days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn exact_15h_is_eligible_and_14h59m_is_ineligible() {
        assert!(meets_weekly_minutes_threshold(900, 15).unwrap());
        assert!(!meets_weekly_minutes_threshold(899, 15).unwrap());
        assert!(window_meets_weekly_threshold(&[900, 900, 900, 900], 15).unwrap());
        assert!(!window_meets_weekly_threshold(&[900, 900, 900, 899], 15).unwrap());
    }

    #[test]
    fn mixed_four_week_blocks_use_exact_integer_averaging() {
        // 1200 + 600 + 1200 + 600 = 3600 min across 4 weeks = exact 900 min/wk (15h)
        let exact = evaluate_four_week_weekly_minutes(&[1200, 600, 1200, 600], 15).unwrap();
        assert!(exact.latest_window_eligible);
        assert!(exact.all_windows_eligible);
        assert_eq!(exact.latest_window_total_minutes, 3600);
        assert_eq!(exact.qualifying_days, 28);

        // 1 minute short across 4 weeks (3599 < 3600) must fail cleanly without float drift
        let short = evaluate_four_week_weekly_minutes(&[1200, 600, 1199, 600], 15).unwrap();
        assert!(!short.latest_window_eligible);
        assert!(!short.all_windows_eligible);
        assert_eq!(short.latest_window_total_minutes, 3599);
        assert_eq!(short.qualifying_days, 0);
    }

    #[test]
    fn rolling_windows_track_transitions_and_backward_qualifying_days() {
        // First 4 weeks average 10h (ineligible), last 4 weeks average 15h (eligible).
        let series = [600, 600, 600, 600, 900, 900, 900, 900];
        let eval = evaluate_four_week_weekly_minutes(&series, 15).unwrap();
        assert_eq!(eval.windows_evaluated, 5);
        assert_eq!(eval.eligible_windows, 1);
        assert_eq!(eval.ineligible_windows, 4);
        assert!(eval.latest_window_eligible);
        assert!(!eval.all_windows_eligible);
        assert_eq!(eval.qualifying_days, 28);
    }

    #[test]
    fn contract_sampling_tracks_mid_window_schedule_change() {
        let contracts = [
            (date!(2025 - 01 - 01), Some(date!(2026 - 10 - 15)), 600_i64),
            (date!(2026 - 10 - 16), None, 1200_i64),
        ];
        // Exit 2026-10-31: 4 sampled week ends are 10/10 (600), 10/17 (1200), 10/24 (1200), 10/31 (1200) -> 4200 >= 3600
        let sampled = sample_four_week_contract_minutes(&contracts, date!(2026 - 10 - 31));
        assert_eq!(sampled, vec![600, 1200, 1200, 1200]);
        let eval = evaluate_four_week_weekly_minutes(&sampled, 15).unwrap();
        assert!(eval.latest_window_eligible);
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert!(evaluate_four_week_weekly_minutes(&[], 15).is_err());
        assert!(evaluate_four_week_weekly_minutes(&[-1], 15).is_err());
        assert!(evaluate_four_week_weekly_minutes(&[900], 0).is_err());
    }
}
