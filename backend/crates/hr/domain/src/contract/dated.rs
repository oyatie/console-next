// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{ContractKind, ContractRow, ContractTerms, PayUnit, in_force, validate_unpaid_terms};
use console_kernel_core::KernelError;
use time::Date;

/// A correction that states no working schedule keeps the recorded one, so a client that does not
/// send the schedule cannot erase it; one that states a schedule replaces it. A row recorded without a
/// wage may stay so.
/// # Errors
/// Refuses a corrected period that no longer contains the recorded effective date.
pub fn correction_terms(
    original: &ContractTerms,
    mut corrected: ContractTerms,
) -> Result<ContractTerms, KernelError> {
    if corrected.daily_minutes.is_none()
        && corrected.scheduled_days_per_week.is_none()
        && corrected.weekly_paid_minutes.is_none()
    {
        corrected.daily_minutes = original.daily_minutes;
        corrected.scheduled_days_per_week = original.scheduled_days_per_week;
        corrected.weekly_paid_minutes = original.weekly_paid_minutes;
    }
    corrected.terms_effective_from = original.terms_effective_from;
    validate_unpaid_terms(&corrected)?;
    Ok(corrected)
}

/// The contract whose wage `next` goes on with: the one in force up to the day before it starts, as long
/// as the kind of work paid for and the time the wage is for stay the same. An hourly wage holds for any
/// hours, a daily one for days of the same length, a monthly or yearly one for the same week. An ended
/// contract says nothing about the new pay.
#[must_use]
pub fn handed_on<'a>(rows: &'a [ContractRow], next: &ContractTerms) -> Option<&'a ContractRow> {
    use ContractKind::{FixedTerm, OpenEnded, PartTime};
    let same = |a: Option<i32>, b: Option<i32>| a.is_none() || b.is_none() || a == b;
    in_force(rows, next.start_date.previous_day()?).filter(|row| {
        let last = &row.terms;
        (last.kind == next.kind
            || [last.kind, next.kind]
                .iter()
                .all(|kind| matches!(kind, OpenEnded | FixedTerm | PartTime)))
            && match last.pay_unit {
                PayUnit::Hourly => true,
                PayUnit::Daily if last.daily_minutes.is_some() && next.daily_minutes.is_some() => {
                    last.daily_minutes == next.daily_minutes
                }
                // Without both days stated, the week is all there is to compare.
                PayUnit::Daily | PayUnit::Monthly | PayUnit::Annual => {
                    last.weekly_minutes == next.weekly_minutes
                        && same(last.daily_minutes, next.daily_minutes)
                        && same(last.scheduled_days_per_week, next.scheduled_days_per_week)
                        && same(last.weekly_paid_minutes, next.weekly_paid_minutes)
                }
            }
    })
}

/// Selects one dated record, preserving the existing all-dates correction semantics.
/// Only a later explicit effective date retains its predecessor until that day.
/// # Errors
/// Refuses a lost/backdated effective date or multiple candidates; never ranks wages.
pub fn terms_on(rows: &[ContractRow], day: Date) -> Result<Option<&ContractRow>, KernelError> {
    for row in rows {
        if let Some(previous) = rows.iter().find(|r| Some(r.id) == row.supersedes_id)
            && previous
                .terms
                .terms_effective_from
                .is_some_and(|on| row.terms.terms_effective_from.is_none_or(|next| next < on))
        {
            return Err(KernelError::conflict(
                "a dated replacement must retain or advance its effective date",
            )
            .with_code("contract_terms_date_lost"));
        }
    }
    let mut candidates = rows.iter().filter(|row| {
        let from = row
            .terms
            .terms_effective_from
            .unwrap_or(row.terms.start_date);
        from <= day
            && row.terms.end_date.is_none_or(|end| day <= end)
            && !rows.iter().any(|next| {
                next.supersedes_id == Some(row.id)
                    && next.terms.terms_effective_from.is_none_or(|on| on <= day)
            })
    });
    let selected = candidates.next();
    if candidates.next().is_some() {
        return Err(
            KernelError::conflict("multiple contract terms cover the requested date")
                .with_code("contract_terms_ambiguous"),
        );
    }
    Ok(selected)
}

/// Exact hours ratio, retained until the consumer applies its required rounding convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthlyStandardHours {
    pub numerator: i64,
    pub denominator: i64,
}

/// The monthly standard hours a 40-hour week with 8 paid weekly-holiday hours takes.
pub const CONVENTION_209: MonthlyStandardHours = MonthlyStandardHours {
    numerator: 209,
    denominator: 1,
};

/// The contractual working day an ordinary daily wage is derived from. The monthly standard
/// hours are the exact ratio, except for a 40-hour week with 8 paid weekly-holiday hours, which
/// takes the 209 hours of the Ministry of Employment and Labor's published convention. No other
/// schedule is rounded (173.8… hours stay 173.8…, never 174).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrdinaryDay {
    pub daily_minutes: i32,
    pub monthly_standard_hours: MonthlyStandardHours,
}

/// 근로기준법 시행령 §6②3·4: (weekly scheduled + paid minutes) × 365 / (7 × 12 × 60).
/// https://www.law.go.kr/LSW/lsLinkCommonInfo.do?lsJoLnkSeq=1031431415
/// Missing schedule facts never imply full-time hours or a paid holiday.
#[must_use]
pub fn monthly_standard_hours(terms: &ContractTerms) -> Option<MonthlyStandardHours> {
    terms.daily_minutes?;
    terms.scheduled_days_per_week?;
    Some(MonthlyStandardHours {
        numerator: (i64::from(terms.weekly_minutes?) + i64::from(terms.weekly_paid_minutes?)) * 365,
        denominator: 7 * 12 * 60,
    })
}

/// The recorded working day, or `None` when the contract records no schedule at all.
/// # Errors
/// Refuses a schedule recorded only in part, or one too short to make an hour a month: each
/// would derive a daily wage from facts the contract does not state.
pub fn ordinary_day(terms: &ContractTerms) -> Result<Option<OrdinaryDay>, KernelError> {
    if terms.daily_minutes.is_none()
        && terms.scheduled_days_per_week.is_none()
        && terms.weekly_paid_minutes.is_none()
    {
        return Ok(None);
    }
    let (Some(daily_minutes), Some(hours)) = (terms.daily_minutes, monthly_standard_hours(terms))
    else {
        return Err(KernelError::conflict(
            "the contract records its working schedule only in part: daily minutes, scheduled days per week, weekly paid minutes and weekly minutes are all required",
        )
        .with_code("contract_schedule_incomplete"));
    };
    // The Ministry of Employment and Labor publishes 209 hours for this week (2,880 × 365 /
    // 5,040 = 208.57…); every other schedule keeps the exact ratio.
    let hours = if terms.weekly_minutes == Some(2400) && terms.weekly_paid_minutes == Some(480) {
        CONVENTION_209
    } else {
        hours
    };
    if hours.numerator < hours.denominator {
        return Err(KernelError::validation(
            "the contract schedule makes less than an hour a month",
        )
        .with_code("contract_schedule_invalid"));
    }
    Ok(Some(OrdinaryDay {
        daily_minutes,
        monthly_standard_hours: hours,
    }))
}

#[cfg(test)]
mod tests;
