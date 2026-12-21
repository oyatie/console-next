// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employee Retirement Benefit Security Act §4① proviso: periods whose 4-week
//! average weekly contractual working hours are under the statutory threshold
//! (15 hours/week = 900 minutes/week) are excluded from the continuous service
//! that severance eligibility and the amount are counted on. All comparisons
//! use exact integer minutes (zero floating point).

use console_kernel_core::KernelError;
use time::{Date, Duration};

pub const MINUTES_PER_HOUR: i64 = 60;
pub const FOUR_WEEK_WINDOW: usize = 4;

/// The service a short-hours proviso leaves: blocks of 4 weeks (28 days),
/// counted back from the exit date, whose contractual weekly average is under
/// the threshold are taken out of the continuous service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceWeeklyHours {
    /// Threshold expressed in integer minutes per week (e.g. 15 * 60 = 900).
    pub min_weekly_minutes: i64,
    /// Service days in blocks averaging under the threshold.
    pub excluded_days: i64,
    /// Service days left once those blocks are taken out.
    pub qualifying_days: i64,
    /// Contractual minutes sampled over the block that ends on the exit date.
    pub latest_block_total_minutes: i64,
    /// Weeks sampled in that block (4 once the service reaches 28 days).
    pub latest_block_weeks: usize,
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

/// Cuts `service_start..=exit_date` into 28-day blocks counted back from the
/// exit (the earliest block keeps the days left over, however few) and samples
/// the `(start, end, weekly minutes)` contracts, given in start order, for
/// each block's schedule at its week ends, so a block shorter than a
/// week is judged by the schedule on its last day. A block whose samples average
/// under the threshold leaves the continuous service; a block whose days no
/// contract with recorded weekly minutes covers carries no evidence of short
/// hours and stays.
pub fn evaluate_service_weekly_minutes(
    contracts: &[(Date, Option<Date>, Option<i64>)],
    service_start: Date,
    exit_date: Date,
    min_weekly_hours: i64,
) -> Result<ServiceWeeklyHours, KernelError> {
    let min_weekly_minutes = min_weekly_minutes(min_weekly_hours)?;
    if exit_date < service_start {
        return Err(KernelError::validation(
            "exit date must be on or after the service start",
        ));
    }
    let service_days = (exit_date - service_start).whole_days() + 1;
    let (mut excluded_days, mut latest) = (0, None);
    let mut block_end = exit_date;
    loop {
        let block_start = block_end
            .saturating_sub(Duration::days(27))
            .max(service_start);
        let samples: Vec<i64> = (0..)
            .map(Duration::weeks)
            .take(FOUR_WEEK_WINDOW)
            .filter_map(|back| block_end.checked_sub(back))
            .filter(|day| *day >= block_start)
            .filter_map(|day| scheduled_weekly_minutes(contracts, day))
            .collect();
        if !samples.is_empty() && !window_meets_weekly_threshold(&samples, min_weekly_hours)? {
            excluded_days += (block_end - block_start).whole_days() + 1;
        }
        if latest.is_none() {
            let total = i64::try_from(sum_non_negative_minutes(&samples)?)
                .map_err(|_| KernelError::validation("four-week total minutes overflow"))?;
            latest = Some((total, samples.len()));
        }
        match block_start.previous_day() {
            Some(day) if block_start > service_start => block_end = day,
            _ => break,
        }
    }
    let (latest_block_total_minutes, latest_block_weeks) = latest.unwrap_or_default();
    Ok(ServiceWeeklyHours {
        min_weekly_minutes,
        excluded_days,
        qualifying_days: service_days - excluded_days,
        latest_block_total_minutes,
        latest_block_weeks,
    })
}

/// The weekly minutes of the latest-starting contract covering `day`, else of
/// the latest one started before it (a lapsed contract's terms carry on). A
/// contract without recorded minutes gives none, and stops an earlier one
/// carrying on.
fn scheduled_weekly_minutes(
    contracts: &[(Date, Option<Date>, Option<i64>)],
    day: Date,
) -> Option<i64> {
    let started = || contracts.iter().rev().filter(|(start, _, _)| *start <= day);
    started()
        .find(|(_, end, _)| end.is_none_or(|end| day <= end))
        .or_else(|| started().next())
        .and_then(|(_, _, minutes)| *minutes)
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

    const LEAVE: Date = date!(2026 - 10 - 31);

    #[test]
    fn a_short_final_block_leaves_only_its_own_days() {
        // 40h/week from 2021-01-01, 10h/week from 2026-10-01. The block 10/04-10/31
        // samples 600 x 4 and leaves; 09/06-10/03 samples 600 + 2400 x 3 and stays.
        let contracts = [
            (
                date!(2021 - 01 - 01),
                Some(date!(2026 - 09 - 30)),
                Some(2400),
            ),
            (date!(2026 - 10 - 01), None, Some(600)),
        ];
        let eval =
            evaluate_service_weekly_minutes(&contracts, date!(2021 - 01 - 01), LEAVE, 15).unwrap();
        let tenure = (LEAVE - date!(2021 - 01 - 01)).whole_days() + 1;
        assert_eq!(eval.excluded_days, 28);
        assert_eq!(eval.qualifying_days, tenure - 28);
        assert_eq!(
            (eval.latest_block_total_minutes, eval.latest_block_weeks),
            (2400, 4)
        );
    }

    #[test]
    fn block_averages_compare_exact_minutes() {
        let at = |minutes| {
            evaluate_service_weekly_minutes(
                &[(date!(2024 - 01 - 01), None, Some(minutes))],
                date!(2024 - 01 - 01),
                LEAVE,
                15,
            )
            .unwrap()
        };
        assert_eq!(at(900).excluded_days, 0);
        let short = at(899);
        assert_eq!(short.qualifying_days, 0);
        assert_eq!(short.latest_block_total_minutes, 3596);
    }

    #[test]
    fn the_leading_remainder_is_judged_on_its_own_days() {
        // 2025-11-01..=2026-10-31 is 365 days: 13 blocks of 28 and the start day
        // left over, judged by its own schedule.
        let start = date!(2025 - 11 - 01);
        let contracts = [
            (start, Some(start), Some(600)),
            (start.next_day().unwrap(), None, Some(2400)),
        ];
        let eval = evaluate_service_weekly_minutes(&contracts, start, LEAVE, 15).unwrap();
        assert_eq!(eval.excluded_days, 1);
        assert_eq!(eval.qualifying_days, 364);
    }

    #[test]
    fn days_without_recorded_minutes_stay_in_the_service() {
        let after = |contracts: &[(Date, Option<Date>, Option<i64>)]| {
            evaluate_service_weekly_minutes(contracts, date!(2021 - 01 - 01), LEAVE, 15)
                .unwrap()
                .excluded_days
        };
        assert_eq!(after(&[(date!(2026 - 10 - 01), None, Some(2400))]), 0);
        // A lapsed short contract carries on, until a contract without minutes starts.
        let lapsed = (
            date!(2021 - 01 - 01),
            Some(date!(2021 - 12 - 31)),
            Some(600),
        );
        let tenure = (LEAVE - date!(2021 - 01 - 01)).whole_days() + 1;
        assert_eq!(after(&[lapsed]), tenure);
        // 2021's blocks leave; the last of them runs to 2022-01-01.
        assert_eq!(after(&[lapsed, (date!(2022 - 01 - 01), None, None)]), 366);
    }

    #[test]
    fn rejects_invalid_inputs() {
        let one = [(LEAVE, None, Some(-1))];
        assert!(evaluate_service_weekly_minutes(&one, LEAVE, LEAVE, 15).is_err());
        assert!(evaluate_service_weekly_minutes(&[], LEAVE, LEAVE, 0).is_err());
        let next = LEAVE.next_day().unwrap();
        assert!(evaluate_service_weekly_minutes(&[], next, LEAVE, 15).is_err());
    }
}
