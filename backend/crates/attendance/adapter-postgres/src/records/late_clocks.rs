// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events that the close of their month, or a payroll lock, did not take in. They are kept
//! like any other, and their days wait for HR until a record holds them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use console_attendance_application::own_month::{LateDay, OwnClock};
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{
    EntryKind, Minutes, evaluate_with_decisions, night_work_mask, scheduled,
};
use console_attendance_domain::schedule::{DayKind, DayPlan, Shift, Window};
use sqlx::{Postgres, Transaction};
use time::macros::offset;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::clocks::{kst, stored_clocks};
use super::entries::current;
use super::roster::{Member, load_members};
use super::thresholds::RecordSettings;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{ScheduleStoreError, org::load_org};

mod closes;
use closes::{DayAt, LeftDays, closed, left_by_month, taken_in};

pub type LateDays = BTreeMap<Date, LateDay>;

/// The minute of its date on which a day was last clocked.
fn last_minute(clock: &OwnClock) -> u16 {
    let minutes = [clock.in_minutes, clock.again_minutes, clock.out_minutes];
    minutes.into_iter().flatten().max().unwrap_or(0)
}

/// Whether the clock alone leaves money due to someone with fixed monthly pay.
///
/// shortcut: a week planned past 40 hours has overtime inside its schedule, which is not looked for
/// here; add it before anyone is told that nothing is due.
fn owed(plan: &DayPlan, clock: &OwnClock, notice: u32) -> bool {
    let window = clock.in_minutes.zip(clock.out_minutes);
    let Some((start, end)) = window.filter(|(start, end)| start < end) else {
        return true;
    };
    let worked = [Window { start, end }];
    let (_, r) = evaluate_with_decisions(plan, Some(EntryKind::Times), &worked, (&[], &[], &[]));
    // On a day off or a holiday all of it is outside the schedule, planned or not.
    let night = plan.shift.as_ref().map(scheduled).unwrap_or_default();
    let night = night.and(night_work_mask()).and(Minutes::of(&worked));
    plan.kind == DayKind::NoSchedule || r.outside_scheduled > notice || night.count() > 0
}

/// The minute of its date up to which a record holds the day: hours without clock times count from
/// the clock-in, breaks included, and work done elsewhere is held as planned.
fn held_until(entry: &EntryRead, clock: &OwnClock, shift: Option<&Shift>) -> u32 {
    match entry.kind {
        EntryKind::Times | EntryKind::ClockInOnly => {
            entry.segments.last().map_or(0, |s| u32::from(s.end))
        }
        EntryKind::OutsideWork | EntryKind::BusinessTrip => shift.map_or(0, |s| u32::from(s.end)),
        EntryKind::Declared => {
            let hours = entry.declared.unwrap_or_default();
            let breaks = shift.map_or(0, |s| s.end - s.start - s.minutes());
            let from = clock.in_minutes.max(shift.map(|s| s.start)).unwrap_or(0);
            u32::from(from) + hours.total() + u32::from(hours.rest.max(breaks))
        }
        EntryKind::Absent | EntryKind::Void => 0,
    }
}

/// The clocked days of `members` that wait for HR. The person's own page, HR's marks, the answer to
/// a clock event and payroll all follow this one rule.
///
/// A day without a record waits when its month was closed or locked before the day had ended or
/// before its last clock event was stored. A recorded day waits when that event was stored after
/// both the close and the record, and runs past the record by more than the minutes the company
/// takes notice of. Closing the month again changes neither.
///
/// shortcut: a day that payroll has answered still waits here; once a table says which pay line
/// holds each day, the mark should say so instead of asking HR for a record.
pub(super) async fn late_days(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    u: &Universe,
    members: &[&Member],
    days: (Date, Date),
) -> Result<HashMap<Uuid, LateDays>, ScheduleStoreError> {
    let months = left_by_month(tx, org, days).await?;
    let (mut late, _) = left_out(tx, org, u, members, &months).await?;
    late.retain(|_, days| {
        days.retain(|_, day| !day.recorded);
        !days.is_empty()
    });
    Ok(late)
}

/// The clocked days of `months` that a close came before, also where a record made since holds
/// them: with the time of each such record.
async fn left_out(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    u: &Universe,
    members: &[&Member],
    months: &[LeftDays],
) -> Result<(HashMap<Uuid, LateDays>, Vec<DayAt>), ScheduleStoreError> {
    let mut late = HashMap::<Uuid, LateDays>::new();
    let (mut days, mut records) = (Vec::new(), Vec::new());
    if months.is_empty() {
        return Ok((late, records));
    }
    let entities = members.iter().flat_map(|m| m.setting_entities());
    let settings = RecordSettings::load(tx, org, entities).await?;
    for month in months {
        let members = members.iter().filter(|m| month.people.contains(&m.id));
        let members: Vec<_> = members.collect();
        let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
        let clocked = stored_clocks(tx, &ids, month.first, month.last).await?;
        let entries = current(tx, month.first, month.last, Some(&ids)).await?;
        for m in members {
            for (day, (clock, stored_at)) in clocked.get(&m.id).into_iter().flatten() {
                let Some(placed) = m.on(*day) else { continue };
                let (_, plan) = u.day(&placed, &u.layers_for(&placed), *day);
                let notice = settings.for_entity(placed.legal_entity_id)?.notice_minutes;
                let entry = entries.get(&(m.id, *day));
                let entry = entry.filter(|e| e.kind != EntryKind::Void);
                let recorded = entry.is_some_and(|entry| {
                    let held = held_until(entry, clock, plan.shift.as_ref());
                    entry.created_at >= *stored_at || u32::from(last_minute(clock)) <= held + notice
                });
                let mut before = *stored_at;
                if recorded || entry.is_none() {
                    let tomorrow = day.midnight() + Duration::days(1);
                    before = before.max(tomorrow.assume_offset(offset!(+9)));
                }
                days.push((m.id, *day, before));
                if let Some(entry) = entry.filter(|_| recorded) {
                    records.push((m.id, *day, entry.created_at));
                }
                // A clock-in alone holds no minutes, like no record.
                let says_else = entry.is_some_and(|e| e.kind != EntryKind::ClockInOnly);
                let found = LateDay {
                    clock: *clock,
                    stored_at: *stored_at,
                    owed: says_else || owed(&plan, clock, notice),
                    recorded,
                };
                late.entry(m.id).or_default().insert(*day, found);
            }
        }
    }
    let closed = closed(tx, org, &days).await?;
    late.retain(|person, days| {
        days.retain(|day, _| closed.contains(&(*person, *day)));
        !days.is_empty()
    });
    Ok((late, records))
}

/// The company's members of `people` and its schedules over these days.
async fn load(
    tx: &mut Transaction<'_, Postgres>,
    people: &[Uuid],
    (first, last): (Date, Date),
) -> Result<(Vec<Member>, Universe), ScheduleStoreError> {
    let members = load_members(tx, first, last, Some(people)).await?;
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (first.year(), last.year())).await?;
    Ok((members, u))
}

/// The company's [`late_days`] for payroll to ask about, and those that a record holds which no
/// close has taken in yet. Today is not among them, as whoever is at work has yet to clock out.
pub async fn payroll_late_days(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    (first, last): (Date, Date),
) -> Result<HashMap<Uuid, LateDays>, ScheduleStoreError> {
    let last = last.min(today_kst() - Duration::days(1));
    let months = left_by_month(tx, org, (first, last)).await?;
    let (Some(from), Some(to)) = (months.first(), months.last()) else {
        return Ok(HashMap::new());
    };
    let people: BTreeSet<Uuid> = months.iter().flat_map(|m| &m.people).copied().collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let (members, u) = load(tx, &people, (from.first, to.last)).await?;
    let members: Vec<_> = members.iter().collect();
    let (mut late, records) = left_out(tx, org, &u, &members, &months).await?;
    let taken_in = taken_in(tx, org, &records).await?;
    late.retain(|person, days| {
        days.retain(|day, _| !taken_in.contains(&(*person, *day)));
        !days.is_empty()
    });
    Ok(late)
}

/// Whether the day of the clock event that `employee` made at `at` waits for HR.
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
    let late = late_days(tx, org, &u, &members, range).await?;
    // After midnight it may have closed the night of the day before.
    let mut days = late.into_values().flatten();
    Ok(days.any(|(day, late)| day == on || late.stored_at >= at))
}

#[cfg(test)]
mod tests;
