// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events that the close of their month, or a payroll lock, did not take in. They are kept
//! like any other, and their days wait for HR until a record holds them or HR keeps the one there
//! is: on its own, or by a save that names the clock events it was decided on.

use std::collections::{BTreeMap, HashMap, HashSet};

use console_attendance_application::own_month::OwnClock;
use console_attendance_application::records_read::{ClockDifference, DayRead, KeptRecord};
use console_attendance_domain::close::MonthState;
use console_attendance_domain::records::{EntryKind, Mark};
use sqlx::{Postgres, Transaction};
use time::macros::offset;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::clocks::{kst, stored_clocks, unrecorded};
use super::entries::current;
use super::roster::{Member, load_members};
use super::thresholds::RecordSettings;
use super::weekly_limit::weeks;
use crate::schedule::universe::Universe;
use crate::schedule::{ScheduleStoreError, org::load_org};

mod approved;
mod closes;
mod day_pay;
mod keep;
mod one_day;
mod over_limit;
mod preview;
use approved::approved;
pub(super) use closes::payroll_lock;
use closes::{closed, left_by_month};
use day_pay::day_pay;
pub(super) use keep::keep_written;
use keep::kept_records;
use one_day::left_outside;
use over_limit::over_limit;
pub(super) use preview::show_left_out;

pub(super) type LateDays = BTreeMap<Date, LateDay>;

/// A day clocked after its close that no record has taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LateDay {
    pub clock: OwnClock,
    pub clock_difference: ClockDifference,
    /// HR's decision that the record stays, made on this clock event or a later one.
    pub kept: Option<KeptRecord>,
    /// The payroll lock in force that alone leaves it out: its attendance month has no close.
    pub payroll_lock: Option<Uuid>,
}

impl LateDay {
    /// What still waits for HR.
    pub fn waiting(&self) -> Option<ClockDifference> {
        self.kept.is_none().then_some(self.clock_difference)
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
        day.clock_difference = late.waiting();
        day.clock = Some(late.clock);
        day.kept = late.kept;
        if let Some(kept) = day.kept.as_mut().filter(|_| !show_operators) {
            kept.by_name.clear();
        }
    }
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
/// Pay may change by what the record or the schedule leaves out, if it is more than the company took
/// notice of when that close was made. The days with less, and with an early arrival, are listed with
/// them too: nothing is left out of pay unseen.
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
    let mut found = Vec::new();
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
                let entity = placed.legal_entity_id;
                let long_span = settings.for_entity(entity)?.long_span_minutes;
                let entry = entries.get(&(m.id, *day));
                let entry = entry.filter(|e| e.kind != EntryKind::Void);
                let Some(left) = left_outside(*day, stored, entry, &plan, long_span) else {
                    continue;
                };
                let tomorrow = (*day + Duration::days(1)).midnight();
                let ended = tomorrow.assume_offset(offset!(+9));
                let stored_at = stored.stored_at;
                let left_by = entry.map_or(ended.max(stored_at), |_| stored_at);
                before.push((m.id, *day, left_by));
                found.push((m.id, *day, stored.clock, left, entity));
            }
        }
    }
    let closed = closed(tx, org, before).await?;
    let unrecorded = found.iter().filter(|(_, _, _, left, _)| left.unrecorded());
    let unrecorded = unrecorded.map(|(person, day, ..)| (*person, *day));
    let unrecorded = unrecorded.filter(|day| closed.contains_key(day));
    let pay = day_pay(tx, org, unrecorded.collect()).await?;
    let (mut outside, mut same) = (Vec::new(), HashSet::new());
    for (person, day, clock, left, entity) in found {
        let on = (person, day);
        let Some(close) = closed.get(&on) else {
            continue;
        };
        let notice = settings.at(entity, close.at)?.notice_minutes;
        let clock_difference = left.past(notice, pay.get(&on).copied().unwrap_or_default());
        if !clock_difference.owed {
            if left.unrecorded() {
                same.insert(on);
            }
            outside.push((on, left.minutes));
        }
        let late_day = LateDay {
            clock,
            clock_difference,
            kept: None,
            payroll_lock: close.payroll_lock,
        };
        late.entry(person).or_default().insert(day, late_day);
    }
    outside.retain(|(_, minutes)| minutes.count() > 0);
    let mut owed = over_limit(tx, u, members, &same).await?;
    owed.extend(approved(tx, org, outside).await?);
    for (person, days) in &mut late {
        for (day, late) in days {
            late.clock_difference.owed |= owed.contains(&(*person, *day));
        }
    }
    let days = || late.values().flat_map(BTreeMap::values);
    let entries: Vec<Uuid> = days()
        .filter_map(|day| day.clock_difference.entry_id)
        .collect();
    let mut kept = kept_records(tx, org, &entries).await?;
    for day in late.values_mut().flat_map(BTreeMap::values_mut) {
        let decided = day
            .clock_difference
            .entry_id
            .and_then(|entry| kept.remove(&entry));
        let decided = decided.filter(|k| k.clocked_at >= day.clock_difference.clocked_at);
        day.kept = decided.map(|kept| KeptRecord {
            time_missing: day.clock_difference.time_missing,
            ..kept
        });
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
    let since = |late: &LateDay| late.clock_difference.clocked_at >= at;
    Ok(days.any(|(day, late)| late.owed() && (day == on || since(&late))))
}
