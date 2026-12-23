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

/// Every run kind owns an independent month sequence: regular, off-cycle and
/// correction runs all use the first month at or after today not already used
/// by that kind for the pay group.
pub fn next_attribution_month(today: Date, occupied: &[Date]) -> Result<Date, KernelError> {
    let mut month = today.replace_day(1).map_err(calendar_error)?;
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

pub fn derive_schedule(
    month: Date,
    pay: PayDateRule,
    base: PeriodRule,
    variable: PeriodRule,
    mut is_business_day: impl FnMut(Date) -> Result<bool, KernelError>,
) -> Result<RunSchedule, KernelError> {
    if month.day() != 1 {
        return Err(KernelError::validation(
            "attribution month must start on day one",
        ));
    }
    pay.validate()?;
    base.validate("base_period")?;
    variable.validate("variable_period")?;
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
    let (base_start, base_end) = period(month, base)?;
    let (variable_start, variable_end) = period(month, variable)?;
    Ok(RunSchedule {
        pay_date,
        pay_date_clamped: requested > last.day(),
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

/// The next `count` regular payrolls whose payday is not before `today`, each with its attribution
/// month. It ends where the holiday calendar does: a payday past it would be a guess.
pub fn upcoming_schedules(
    today: Date,
    pay: PayDateRule,
    base: PeriodRule,
    variable: PeriodRule,
    count: usize,
    mut is_business_day: impl FnMut(Date) -> Result<bool, KernelError>,
) -> Result<Vec<(Date, RunSchedule)>, KernelError> {
    let this_month = today.replace_day(1).map_err(calendar_error)?;
    // One month early: a payday moved off a holiday can land in the month after its own.
    let mut month = shift_month(this_month, -(pay.month_offset as i8) - 1)?;
    let mut upcoming = Vec::with_capacity(count);
    while upcoming.len() < count {
        match derive_schedule(month, pay, base, variable, &mut is_business_day) {
            Ok(run) if run.pay_date >= today => upcoming.push((month, run)),
            Ok(_) => {}
            Err(e) if e.code == Some("holiday_calendar_missing") => break,
            Err(e) => return Err(e),
        }
        month = shift_month(month, 1)?;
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
