// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events that the close of their month, or a payroll lock, did not take in. They are kept
//! like any other, and their days wait for HR until a record holds them or HR keeps the one there
//! is: on its own, or by a save that names the clock events it was decided on.

use std::collections::{BTreeMap, HashMap};

use console_attendance_application::own_month::OwnClock;
use console_attendance_application::records_read::{AfterClose, DayRead, EntryRead, KeptRecord};
use console_attendance_domain::close::MonthState;
use console_attendance_domain::records::{
    EntryKind, Mark, Minutes, OpenClockIn, Thresholds, night_work_mask, open_clock_in, scheduled,
};
use console_attendance_domain::schedule::{DayKind, DayPlan, Shift, Window};
use sqlx::{Postgres, Transaction};
use time::macros::offset;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::clocks::{StoredClock, kst, stored_clocks, unrecorded};
use super::entries::current;
use super::roster::{Member, load_members};
use super::thresholds::RecordSettings;
use super::weekly_limit::weeks;
use crate::schedule::universe::Universe;
use crate::schedule::{ScheduleStoreError, org::load_org};

mod approved;
mod closes;
mod keep;
mod over_limit;
mod preview;
mod same_pay;
use approved::approved;
pub(super) use closes::payroll_lock;
use closes::{closed, left_by_month};
pub(super) use keep::keep_written;
use keep::kept_records;
use over_limit::over_limit;
pub(super) use preview::show_left_out;
use same_pay::same_pay;

pub(super) type LateDays = BTreeMap<Date, LateDay>;

/// A day clocked after its close that no record has taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LateDay {
    pub clock: OwnClock,
    pub after_close: AfterClose,
    /// HR's decision that the record stays, made on this clock event or a later one.
    pub kept: Option<KeptRecord>,
    /// The payroll lock in force that alone leaves it out: its attendance month has no close.
    pub payroll_lock: Option<Uuid>,
}

impl LateDay {
    /// What still waits for HR.
    pub fn waiting(&self) -> Option<AfterClose> {
        self.kept.is_none().then_some(self.after_close)
    }

    /// No record can stay as it is: there is none, or only a clock-in.
    fn unrecorded(&self) -> bool {
        self.after_close.entry_id.is_none()
    }

    /// Whether pay may change by it and nobody has decided yet.
    pub fn owed(&self) -> bool {
        self.waiting().is_some_and(|late| late.owed)
    }
}

/// In a closed month nothing is left to record for a day clocked as scheduled.
pub(super) fn settle(late: Option<&LateDay>, month: MonthState, marks: &mut Vec<Mark>) {
    let waiting = late
        .filter(|_| !month.takes_writes())
        .and_then(LateDay::waiting);
    if waiting.is_some_and(|late| !late.owed) {
        marks.retain(|mark| *mark != Mark::NoRecord);
    }
}

/// Puts the clock on the days of one person that no record holds, and what came after the close on
/// its days. Who kept a record is named only to whoever may see who entered one.
pub(super) fn show_clocks(
    days: &mut [DayRead],
    mut clocks: BTreeMap<Date, OwnClock>,
    mut late: LateDays,
    show_operators: bool,
) {
    for day in days {
        day.clock = unrecorded(clocks.remove(&day.date), day.entry.as_ref());
        let Some(late) = late.remove(&day.date) else {
            continue;
        };
        day.after_close = late.waiting();
        day.clock = Some(late.clock);
        day.kept = late.kept;
        if let Some(kept) = day.kept.as_mut().filter(|_| !show_operators) {
            kept.by_name.clear();
        }
    }
}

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

/// Whether the clock alone leaves money due to someone with fixed monthly pay ([`same_pay`]).
/// Minutes before the planned start count only where they were [`approved`], and overtime inside
/// the schedule is looked for by [`over_limit`].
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
fn left_outside(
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

/// The days of `members` clocked after a close. The person's own page, HR's marks and the answer to
/// a clock event all follow this one rule.
///
/// A day without a record is one when its month was closed or locked before the day had ended or
/// before its last clock event was stored. A recorded day is one when that event was stored after
/// the close, and the record leaves minutes out: a record typed later does not show that anyone saw
/// the clock events. Closing the month again changes neither, nor does opening it: what is clocked
/// meanwhile is in no record either, and the month locks again by itself.
///
/// Pay may change by minutes past the end of the plan or the record, more than the company takes
/// notice of. The days with less, and with minutes before the start, are listed with them too:
/// nothing is left out of pay unseen.
///
/// `members` and `u` cover the [`weeks`] of `days`, and the members are not cut down to what the
/// reader may see: whoever reads, the same days wait. A reader shows only the days it may.
pub(super) async fn late_days(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    u: &Universe,
    members: &[&Member],
    days: (Date, Date),
    settings: &mut RecordSettings,
) -> Result<HashMap<Uuid, LateDays>, ScheduleStoreError> {
    let mut late = HashMap::<Uuid, LateDays>::new();
    let months = left_by_month(tx, org, days).await?;
    if months.is_empty() {
        return Ok(late);
    }
    let entities = members.iter().flat_map(|m| m.setting_entities());
    settings.add(tx, org, entities).await?;
    let mut before = Vec::new();
    let mut outside = Vec::new();
    for month in months {
        let members = members.iter().filter(|m| month.people.contains(&m.id));
        let members: Vec<_> = members.collect();
        let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
        let clocked = stored_clocks(tx, &ids, month.first, month.last).await?;
        let entries = current(tx, month.first, month.last, Some(&ids)).await?;
        for m in members {
            for (day, stored) in clocked.get(&m.id).into_iter().flatten() {
                let Some(placed) = m.on(*day) else { continue };
                let (_, plan) = u.day(&placed, &u.layers_for(&placed), *day);
                let settings = settings.for_entity(placed.legal_entity_id)?;
                let entry = entries.get(&(m.id, *day));
                let entry = entry.filter(|e| e.kind != EntryKind::Void);
                let left = left_outside(*day, stored, entry, &plan, settings);
                let Some((after_close, minutes)) = left else {
                    continue;
                };
                if !after_close.owed && minutes.count() > 0 {
                    outside.push(((m.id, *day), minutes));
                }
                let tomorrow = (*day + Duration::days(1)).midnight();
                let ended = tomorrow.assume_offset(offset!(+9));
                let stored_at = stored.stored_at;
                let left_by = entry.map_or(ended.max(stored_at), |_| stored_at);
                before.push((m.id, *day, left_by));
                let found = LateDay {
                    clock: stored.clock,
                    after_close,
                    kept: None,
                    payroll_lock: None,
                };
                late.entry(m.id).or_default().insert(*day, found);
            }
        }
    }
    let closed = closed(tx, org, before).await?;
    late.retain(|person, days| {
        days.retain(|day, late| {
            let closed = closed.get(&(*person, *day));
            late.payroll_lock = closed.copied().flatten();
            closed.is_some()
        });
        !days.is_empty()
    });
    let as_scheduled = late.iter().flat_map(|(person, days)| {
        let days = days
            .iter()
            .filter(|(_, late)| late.unrecorded() && !late.after_close.owed);
        days.map(|(day, _)| (*person, *day))
    });
    let mut same = same_pay(tx, org, as_scheduled.collect()).await?;
    let over = over_limit(tx, u, members, &same).await?;
    same.retain(|day| !over.contains(day));
    let approved = approved(tx, org, outside).await?;
    for (person, days) in &mut late {
        for (day, late) in days {
            let day = (*person, *day);
            let unpaid = late.unrecorded() && !same.contains(&day);
            late.after_close.owed |= unpaid || approved.contains(&day);
        }
    }
    let days = || late.values().flat_map(BTreeMap::values);
    let entries: Vec<Uuid> = days().filter_map(|day| day.after_close.entry_id).collect();
    let mut kept = kept_records(tx, org, &entries).await?;
    for day in late.values_mut().flat_map(BTreeMap::values_mut) {
        let decided = day
            .after_close
            .entry_id
            .and_then(|entry| kept.remove(&entry));
        day.kept = decided.filter(|k| k.clocked_at >= day.after_close.clocked_at);
    }
    Ok(late)
}

/// The company's members of `people` and its schedules over the weeks of these days.
async fn load(
    tx: &mut Transaction<'_, Postgres>,
    people: &[Uuid],
    (first, last): (Date, Date),
) -> Result<(Vec<Member>, Universe), ScheduleStoreError> {
    let (first, last) = weeks(first, last);
    let members = load_members(tx, first, last, Some(people)).await?;
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (first.year(), last.year())).await?;
    Ok((members, u))
}

/// Whether HR takes over the day of the clock event that `employee` made at `at`.
pub async fn waits_for_hr(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    at: OffsetDateTime,
) -> Result<bool, ScheduleStoreError> {
    let (on, _) = kst(at);
    let range = (on - Duration::days(1), on);
    let months = left_by_month(tx, org, range).await?;
    if !months.iter().any(|m| m.people.contains(&employee)) {
        return Ok(false);
    }
    let (members, u) = load(tx, &[employee], range).await?;
    let members: Vec<_> = members.iter().collect();
    let mut settings = RecordSettings::default();
    let late = late_days(tx, org, &u, &members, range, &mut settings).await?;
    // After midnight it may have closed the night of the day before.
    let mut days = late.into_values().flatten();
    Ok(days.any(|(day, late)| late.owed() && (day == on || late.after_close.clocked_at >= at)))
}

#[cfg(test)]
mod tests;
