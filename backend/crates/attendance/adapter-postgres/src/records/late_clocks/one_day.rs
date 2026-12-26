// SPDX-License-Identifier: LicenseRef-Proprietary
//! What one clocked day leaves outside its record, or outside its schedule where it has none, and
//! whether money may be due for it.

use console_attendance_application::own_month::OwnClock;
use console_attendance_application::records_read::{AfterClose, EntryRead};
use console_attendance_domain::records::{
    EntryKind, Minutes, OpenClockIn, Thresholds, night_work_mask, open_clock_in, scheduled,
};
use console_attendance_domain::schedule::{DayKind, DayPlan, Shift, Window};
use time::{Date, OffsetDateTime};

use crate::records::clocks::{StoredClock, kst};

/// The minute of its date on which a day was last clocked.
fn last_minute(clock: &OwnClock) -> u16 {
    let minutes = [clock.in_minutes, clock.again_minutes, clock.out_minutes];
    minutes.into_iter().flatten().max().unwrap_or(0)
}

/// The minutes of its date that were clocked, away in between left out; none while a clock-out or a
/// clock-in is missing.
fn clocked(stored: &StoredClock) -> Option<Minutes> {
    stored.clock.in_minutes.and(stored.clock.out_minutes)?;
    let stretches = stored.stretches.iter();
    let stretches = stretches.map(|&(start, end)| Minutes::window(Window { start, end }));
    Some(stretches.fold(Minutes::default(), Minutes::or))
}

/// Whether the clock alone leaves money due to someone with fixed monthly pay (`same_pay`). Minutes
/// before the planned start count only where they were `approved`, and overtime inside the schedule
/// is looked for by `over_limit`.
fn owed(plan: &DayPlan, clocked: Option<Minutes>, notice: u32) -> bool {
    let Some(clocked) = clocked.filter(|clocked| clocked.count() > 0) else {
        return true;
    };
    let shift = plan.shift.as_ref();
    let night = shift.map(scheduled).unwrap_or_default();
    let night = night.and(night_work_mask()).and(clocked);
    let start = shift.filter(|_| plan.kind == DayKind::Work);
    let start = start.map_or(0, |shift| shift.start);
    let outside = outside_schedule(plan, clocked).after(start);
    plan.kind == DayKind::NoSchedule || outside.count() > notice || night.count() > 0
}

/// `Recognition::outside_scheduled` of a day clocked like this, without the list of its intervals:
/// a month of a large company asks for thousands of days.
fn outside_schedule(plan: &DayPlan, clocked: Minutes) -> Minutes {
    let regular_day = plan.kind == DayKind::Work;
    let shift = plan
        .shift
        .as_ref()
        .filter(|_| regular_day || plan.holiday_work);
    let breaks = shift.map_or_else(Minutes::default, |s| Minutes::of(&s.breaks));
    // On a day off or a holiday all of it is outside the schedule, planned or not.
    let planned = shift
        .filter(|_| regular_day)
        .map(scheduled)
        .unwrap_or_default();
    clocked.minus(breaks).minus(planned)
}

/// The minutes of its date that a record holds: hours without clock times count from the clock-in,
/// breaks included, and work done elsewhere is held as planned.
fn held(entry: &EntryRead, clock: &OwnClock, shift: Option<&Shift>) -> Window {
    let (start, end) = match entry.kind {
        EntryKind::Times | EntryKind::ClockInOnly => {
            let (first, last) = (entry.segments.first(), entry.segments.last());
            (first.map_or(0, |s| s.start), last.map_or(0, |s| s.end))
        }
        EntryKind::OutsideWork | EntryKind::BusinessTrip => {
            shift.map_or((0, 0), |s| (s.start, s.end))
        }
        EntryKind::Declared => {
            let hours = entry.declared.unwrap_or_default();
            let breaks = shift.map_or(0, |s| s.end - s.start - s.minutes());
            let from = clock.in_minutes.max(shift.map(|s| s.start)).unwrap_or(0);
            let hours = hours.total() + u32::from(hours.rest.max(breaks));
            let hours = u16::try_from(hours).unwrap_or(u16::MAX);
            (from, from.saturating_add(hours))
        }
        EntryKind::Absent | EntryKind::Void => (0, 0),
    };
    Window { start, end }
}

/// Whether the person is still at work: a clock-in of today or last night that nobody missed the
/// clock-out of yet.
///
/// shortcut: overtime approved after the shift is not looked at; read the decisions here if a shift
/// approved for over four hours longer is marked while it goes on.
fn at_work(clock: &OwnClock, plan: &DayPlan, now: i64, long_span: u32) -> bool {
    let open = clock.again_minutes.or(clock.in_minutes);
    let Some(clock_in) = open.filter(|_| clock.out_minutes.is_none()) else {
        return false;
    };
    let end = plan.shift.as_ref().map(|s| s.end);
    open_clock_in(clock_in, end, long_span, now) == OpenClockIn::AtWork
}

/// The minutes of a planned day of work that were not clocked, away in between included.
fn short(plan: &DayPlan, clocked: Option<Minutes>) -> Option<u32> {
    let shift = plan.shift.as_ref().filter(|_| plan.kind == DayKind::Work)?;
    Some(scheduled(shift).minus(clocked?).count())
}

/// What a day clocked like `stored` leaves outside `entry`, its record if it has one, and those
/// minutes. None where the record covers them all, while the person is still at work, and while
/// whoever left early may come back before the planned end.
pub(super) fn left_outside(
    day: Date,
    stored: &StoredClock,
    entry: Option<&EntryRead>,
    plan: &DayPlan,
    settings: Thresholds,
) -> Option<(AfterClose, Minutes)> {
    let (clock, clocked) = (&stored.clock, clocked(stored));
    let held = entry.map(|e| held(e, clock, plan.shift.as_ref()));
    // A clock-in alone holds no minutes, like no record.
    let entry = entry.filter(|e| e.kind != EntryKind::ClockInOnly);
    let outside = clocked.map(|clocked| match held.filter(|_| entry.is_some()) {
        Some(held) => clocked.minus(Minutes::window(held)),
        None => outside_schedule(plan, clocked),
    });
    let past = |held: Window| {
        u32::from(last_minute(clock)) > u32::from(held.end) + settings.notice_minutes
    };
    let past = held.is_none_or(past);
    let (today, minute) = kst(OffsetDateTime::now_utc());
    let now = (today - day).whole_minutes() + minute;
    let covered = !past && outside.is_none_or(|minutes| minutes.count() == 0);
    if covered || at_work(clock, plan, now, settings.long_span_minutes) {
        return None;
    }
    let short = short(plan, clocked).filter(|m| entry.is_none() && *m > settings.notice_minutes);
    let end = plan.shift.as_ref().map_or(0, |s| s.end);
    if short.is_some() && now < end.into() {
        return None;
    }
    let late = AfterClose {
        owed: match entry {
            Some(_) => past,
            None => short.is_some() || owed(plan, clocked, settings.notice_minutes),
        },
        clocked_at: stored.stored_at,
        entry_id: entry.map(|e| e.id),
        left_out_minutes: outside.map(Minutes::count),
        short_minutes: short,
    };
    Some((late, outside.unwrap_or_default()))
}

#[cfg(test)]
mod tests;
