// SPDX-License-Identifier: LicenseRef-Proprietary
//! One calendar derivation for previews and persisted run snapshots.
use console_kernel_core::KernelError;
use time::{Date, Duration, Month};

use crate::pay_groups::{
    AttendanceCutoffRule, NonBusinessDay, PayDateRule, PayDay, PeriodRule, PeriodStart,
};

#[derive(Debug, PartialEq, Eq)]
pub struct RunSchedule {
    pub pay_date: Date,
    pub pay_date_clamped: bool,
    pub base_start: Date,
    pub base_end: Date,
    pub variable_start: Date,
    pub variable_end: Date,
}

fn shift_month(month: Date, offset: i8) -> Result<Date, KernelError> {
    let index = month.year() * 12 + i32::from(month.month() as u8) - 1 + i32::from(offset);
    let next = Month::try_from((index.rem_euclid(12) + 1) as u8).map_err(calendar_error)?;
    Date::from_calendar_date(index.div_euclid(12), next, 1).map_err(calendar_error)
}

fn calendar_error(_: impl std::fmt::Display) -> KernelError {
    KernelError::validation("run schedule is outside the supported calendar")
}

/// The month the next run is for: the first without one whose payday falls in the month of `today`
/// or later. A payday that has passed this month still counts, as its run can be made late. Every
/// run kind owns an independent month sequence, so `occupied` holds the months of one kind.
pub fn next_attribution_month(
    today: Date,
    pay: PayDateRule,
    occupied: &[Date],
    is_business_day: impl FnMut(Date) -> Result<bool, KernelError>,
) -> Result<Date, KernelError> {
    pay.validate()?;
    let this_month = today.replace_day(1).map_err(calendar_error)?;
    let month = shift_month(this_month, -(pay.month_offset as i8))?;
    // A payday on a holiday can move past the end of its own month, into this one.
    let earlier = shift_month(month, -1)?;
    let moved = pay.non_business_day == NonBusinessDay::Next
        && pay_date(earlier, pay, is_business_day)?.0 >= this_month;
    first_free(if moved { earlier } else { month }, occupied)
}

fn first_free(mut month: Date, occupied: &[Date]) -> Result<Date, KernelError> {
    while occupied.contains(&month) {
        month = shift_month(month, 1)?;
    }
    Ok(month)
}

fn period(month: Date, rule: PeriodRule) -> Result<(Date, Date), KernelError> {
    let day = match rule.start_day {
        PeriodStart::First => 1,
        PeriodStart::Day(day) => day,
    };
    let start_month = shift_month(month, rule.month_offset)?;
    let start = start_month.replace_day(day).map_err(calendar_error)?;
    let end = shift_month(start_month, 1)?
        .replace_day(day)
        .map_err(calendar_error)?
        .previous_day()
        .ok_or_else(|| calendar_error("period end"))?;
    Ok((start, end))
}

/// The day `month` is paid, and whether its month was too short for the day the rule names.
fn pay_date(
    month: Date,
    pay: PayDateRule,
    mut is_business_day: impl FnMut(Date) -> Result<bool, KernelError>,
) -> Result<(Date, bool), KernelError> {
    let pay_month = shift_month(month, pay.month_offset as i8)?;
    let last = shift_month(pay_month, 1)?
        .previous_day()
        .ok_or_else(|| calendar_error("month end"))?;
    let requested = match pay.day {
        PayDay::LastDay => last.day(),
        PayDay::Day(day) => day,
    };
    let mut pay_date = pay_month
        .replace_day(requested.min(last.day()))
        .map_err(calendar_error)?;
    while !is_business_day(pay_date)? {
        let step = match pay.non_business_day {
            NonBusinessDay::Previous => -1,
            NonBusinessDay::Next => 1,
        };
        pay_date = pay_date
            .checked_add(Duration::days(step))
            .ok_or_else(|| calendar_error("pay date"))?;
    }
    Ok((pay_date, requested > last.day()))
}

pub fn derive_schedule(
    month: Date,
    pay: PayDateRule,
    base: PeriodRule,
    variable: PeriodRule,
    is_business_day: impl FnMut(Date) -> Result<bool, KernelError>,
) -> Result<RunSchedule, KernelError> {
    if month.day() != 1 {
        return Err(KernelError::validation(
            "attribution month must start on day one",
        ));
    }
    pay.validate()?;
    base.validate("base_period")?;
    variable.validate("variable_period")?;
    let (pay_date, pay_date_clamped) = pay_date(month, pay, is_business_day)?;
    let (base_start, base_end) = period(month, base)?;
    let (variable_start, variable_end) = period(month, variable)?;
    Ok(RunSchedule {
        pay_date,
        pay_date_clamped,
        base_start,
        base_end,
        variable_start,
        variable_end,
    })
}

/// Regular payday for the base period containing the last working day. An
/// advance payday already past at retirement moves to the next company cycle.
pub fn exit_regular_pay_date(
    last_working_day: Date,
    pay: PayDateRule,
    base: PeriodRule,
    mut is_business_day: impl FnMut(Date) -> Result<bool, KernelError>,
) -> Result<Date, KernelError> {
    base.validate("base_period")?;
    let start_day = match base.start_day {
        PeriodStart::First => 1,
        PeriodStart::Day(day) => day,
    };
    let month = last_working_day.replace_day(1).map_err(calendar_error)?;
    let offset = -base.month_offset - i8::from(last_working_day.day() < start_day);
    let mut attribution = shift_month(month, offset)?;
    loop {
        let schedule = derive_schedule(attribution, pay, base, base, &mut is_business_day)?;
        if schedule.pay_date > last_working_day {
            return Ok(schedule.pay_date);
        }
        attribution = shift_month(attribution, 1)?;
    }
}

/// The next `count` months a run can be made for, each as its run would be made. It ends where the
/// holiday calendar does: a payday past it would be a guess.
pub fn upcoming_schedules(
    today: Date,
    pay: PayDateRule,
    base: PeriodRule,
    variable: PeriodRule,
    occupied: &[Date],
    count: usize,
    mut is_business_day: impl FnMut(Date) -> Result<bool, KernelError>,
) -> Result<Vec<(Date, RunSchedule)>, KernelError> {
    let mut upcoming = Vec::with_capacity(count);
    let mut next = next_attribution_month(today, pay, occupied, &mut is_business_day);
    while upcoming.len() < count {
        let run = next.and_then(|month| {
            let run = derive_schedule(month, pay, base, variable, &mut is_business_day)?;
            Ok((month, run))
        });
        match run {
            Ok((month, run)) => {
                next = shift_month(month, 1).and_then(|month| first_free(month, occupied));
                upcoming.push((month, run));
            }
            Err(e) if e.code == Some("holiday_calendar_missing") => break,
            Err(e) => return Err(e),
        }
    }
    Ok(upcoming)
}

pub fn derive_cutoff_date(
    month: Date,
    rule: AttendanceCutoffRule,
    pay_date: Date,
) -> Result<Date, KernelError> {
    rule.validate()?;
    let cutoff_month = shift_month(month, rule.month_offset as i8)?;
    let last = shift_month(cutoff_month, 1)?
        .previous_day()
        .ok_or_else(|| calendar_error("cutoff month end"))?;
    let requested = match rule.day {
        PayDay::LastDay => last.day(),
        PayDay::Day(day) => day,
    };
    let cutoff = cutoff_month
        .replace_day(requested.min(last.day()))
        .map_err(calendar_error)?;
    if cutoff > pay_date {
        return Err(KernelError::validation(
            "attendance cutoff date must not be after the pay date",
        )
        .with_field("attendance_cutoff_rule"));
    }
    Ok(cutoff)
}
