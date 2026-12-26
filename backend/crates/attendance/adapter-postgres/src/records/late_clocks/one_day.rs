// SPDX-License-Identifier: LicenseRef-Proprietary
//! What one clocked day leaves outside its record, or outside its schedule where it has none, and
//! whether money may be due for it. All of it follows from the stretches that were clocked.

use console_attendance_application::own_month::OwnClock;
use console_attendance_application::records_read::{AfterClose, EntryRead};
use console_attendance_domain::records::{
    EntryKind, Minutes, OpenClockIn, night_work_mask, open_clock_in, scheduled,
};
use console_attendance_domain::schedule::{DayKind, DayPlan, Window};
use time::{Date, OffsetDateTime};

use crate::records::clocks::{StoredClock, kst};

/// The stretches worked that day, and whether nobody knows how long the last one was. Where its
/// clock-in or clock-out is missing, the time that the record holds beside it (`held`) stands in.
fn stretches(stored: &StoredClock, held: &[Window]) -> (Vec<Window>, bool) {
    let complete = stored.stretches.iter();
    let mut worked: Vec<_> = complete
        .map(|&(start, end)| Window { start, end })
        .collect();
    let last = worked.last().map_or(0, |w| w.end);
    let clock = &stored.clock;
    let beside = match (clock.again_minutes.or(clock.in_minutes), clock.out_minutes) {
        (_, Some(end)) if end == last => return (worked, false),
        (_, Some(end)) => {
            let record = held.iter().rfind(|w| w.start < end);
            record.map(|w| (w.start.max(last), end))
        }
        (Some(start), None) => {
            let record = held.iter().find(|w| w.end > start);
            record.map(|w| (start, w.end))
        }
        (None, None) => None,
    };
    let open = beside.is_none();
    worked.extend(beside.map(|(start, end)| Window { start, end }));
    (worked, open)
}

/// The minutes before the planned start of a stretch that runs into the shift. Work that ended
/// before the shift began is no early arrival.
fn early(plan: &DayPlan, worked: &[Window]) -> Minutes {
    let shift = plan.shift.as_ref().filter(|_| plan.kind == DayKind::Work);
    let Some(start) = shift.map(|shift| shift.start) else {
        return Minutes::default();
    };
    let into_it = worked.iter().filter(|w| w.end >= start).copied();
    Minutes::of(&into_it.collect::<Vec<_>>()).before(start)
}

/// The planned breaks that hold on the day.
fn breaks(plan: &DayPlan) -> Minutes {
    let shift = plan.shift.as_ref();
    let shift = shift.filter(|_| plan.kind == DayKind::Work || plan.holiday_work);
    shift.map_or_else(Minutes::default, |s| Minutes::of(&s.breaks))
}

/// `Recognition::outside_scheduled` of a day clocked like this, without the list of its intervals:
/// a month of a large company asks for thousands of days.
fn outside_schedule(plan: &DayPlan, clocked: Minutes) -> Minutes {
    // On a day off or a holiday all of it is outside the schedule, planned or not.
    let planned = plan.shift.as_ref().filter(|_| plan.kind == DayKind::Work);
    let planned = planned.map(scheduled).unwrap_or_default();
    clocked.minus(breaks(plan)).minus(planned)
}

/// The times that a record holds. Work done elsewhere and hours typed without clock times stand for the
/// shift.
fn held(entry: &EntryRead, plan: &DayPlan) -> Vec<Window> {
    match entry.kind {
        EntryKind::Times => entry.segments.clone(),
        EntryKind::OutsideWork | EntryKind::BusinessTrip | EntryKind::Declared => {
            let shift = plan.shift.iter();
            shift
                .map(|s| Window {
                    start: s.start,
                    end: s.end,
                })
                .collect()
        }
        _ => Vec::new(),
    }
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

/// What one clocked day leaves out of its record, or out of its schedule where it has none.
#[derive(Debug, Clone, Copy)]
pub(super) struct LeftOut {
    /// Where an approval may lie that makes pay due for the minutes.
    pub minutes: Minutes,
    /// But for what the company's notice and the person's pay decide.
    after_close: AfterClose,
    /// Clocked outside the record, or without one outside the schedule.
    outside: u32,
    /// Pay may change by these: neither held by the record nor an early arrival.
    due: u32,
    /// Planned and not clocked, away in between included, where there is no record.
    short: u32,
    /// All that was worked, breaks left out.
    worked: u32,
    /// Pay may change whatever the minutes are.
    always: bool,
}

impl LeftOut {
    /// No record can stay as it is: there is none, or only a clock-in.
    pub fn unrecorded(&self) -> bool {
        self.after_close.entry_id.is_none()
    }

    /// What waits for HR in a company that takes notice of more than `notice` minutes. Without a record
    /// the day's schedule is paid only `by_month`: else nothing of the day is.
    pub fn past(&self, notice: u32, by_month: bool) -> AfterClose {
        let short_minutes = Some(self.short).filter(|minutes| *minutes > notice);
        let unpaid = self.unrecorded() && !by_month;
        let left_out = if unpaid { self.worked } else { self.outside };
        AfterClose {
            owed: self.always || unpaid || short_minutes.is_some() || self.due > notice,
            left_out_minutes: Some(left_out).filter(|m| !self.after_close.time_missing || *m > 0),
            short_minutes,
            ..self.after_close
        }
    }
}

/// The stretches clocked like `stored`, less what `entry` counts and less the breaks: `entry` is the
/// day's record if it has one, and the schedule stands in for it where there is none. None where
/// nothing is left, while the person is still at work, and while whoever left early may come back
/// before the planned end.
pub(super) fn left_outside(
    day: Date,
    stored: &StoredClock,
    entry: Option<&EntryRead>,
    plan: &DayPlan,
    long_span: u32,
) -> Option<LeftOut> {
    let clock = &stored.clock;
    let (today, minute) = kst(OffsetDateTime::now_utc());
    let now = (today - day).whole_minutes() + minute;
    // A clock-in alone holds no minutes, like no record. It is all there is where nothing else was
    // clocked.
    let clock_in_only = |e: &&EntryRead| e.kind == EntryKind::ClockInOnly;
    let nothing_else = clock.out_minutes.is_none() && stored.stretches.is_empty();
    if at_work(clock, plan, now, long_span) || entry.filter(clock_in_only).is_some() && nothing_else
    {
        return None;
    }
    let entry = entry.filter(|e| !clock_in_only(e));
    let held = entry.map_or_else(Vec::new, |e| held(e, plan));
    let (worked, open) = stretches(stored, &held);
    let (clocked, early) = (Minutes::of(&worked), early(plan, &worked));
    let worked = clocked.minus(breaks(plan)).count();
    let mut minutes = match entry {
        Some(_) => clocked.minus(breaks(plan)).minus(Minutes::of(&held)),
        None => outside_schedule(plan, clocked),
    };
    let mut count = minutes.count();
    let mut due = minutes.minus(early).count();
    if let Some(hours) = entry.and_then(|e| e.declared) {
        // Typed hours have no times, so only the totals can be compared.
        let rest = clocked.and(breaks(plan)).count().max(hours.rest.into());
        count = (clocked.count().saturating_sub(rest)).saturating_sub(hours.total());
        due = count.saturating_sub(early.count());
        minutes = if count > 0 {
            outside_schedule(plan, clocked)
        } else {
            Minutes::default()
        };
    }
    if entry.is_some() && count == 0 && !open {
        return None;
    }
    let shift = plan
        .shift
        .as_ref()
        .filter(|_| plan.kind == DayKind::Work && entry.is_none());
    let shift = shift.map(|shift| (scheduled(shift), i64::from(shift.end)));
    let short = shift
        .filter(|_| !open)
        .map_or(0, |(planned, _)| planned.minus(clocked).count());
    if short > 0 && shift.is_some_and(|(_, end)| now < end) {
        return None;
    }
    let night = shift.map(|(planned, _)| planned.and(night_work_mask()).and(clocked));
    let night = night.is_some_and(|minutes| minutes.count() > 0);
    let unplanned = entry.is_none() && (plan.kind == DayKind::NoSchedule || clocked.count() == 0);
    Some(LeftOut {
        minutes,
        after_close: AfterClose {
            owed: false,
            clocked_at: stored.stored_at,
            entry_id: entry.map(|e| e.id),
            left_out_minutes: None,
            short_minutes: None,
            time_missing: open,
        },
        outside: count,
        due,
        short,
        worked,
        always: open || unplanned || night,
    })
}

#[cfg(test)]
mod tests;
