// SPDX-License-Identifier: LicenseRef-Proprietary
//! The days on which work as scheduled is overtime all the same: a week past 40 hours, as a rotation
//! may plan it, or past the hours of a part-time contract. Fixed monthly pay does not hold that.

use std::collections::{BTreeSet, HashMap, HashSet};

use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{
    EntryKind, Minutes, PlannedVsActual, UNSCHEDULED_REGULAR_MINUTES, declared_planned_vs_actual,
    holiday_kind, scheduled,
};
use console_attendance_domain::schedule::{DayKind, DayPlan};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use crate::records::entries::current;
use crate::records::roster::Member;
use crate::records::weekly_limit::{PartTime, apply, weeks};
use crate::schedule::ScheduleStoreError;
use crate::schedule::universe::Universe;

/// Those of `days` that add overtime to their week, by the rule that pay applies ([`apply`]). The
/// other days count as recorded, and as planned while nothing is recorded: HR may still record it.
/// `members` and `u` cover [`weeks`] of the days, whatever the reader may see.
///
/// shortcut: leave in the week is not taken off its planned hours, so such a day may be asked
/// about without need. Read the leave of the week here if that happens often.
pub(super) async fn over_limit(
    tx: &mut Transaction<'_, Postgres>,
    u: &Universe,
    members: &[&Member],
    days: &HashSet<(Uuid, Date)>,
) -> Result<HashSet<(Uuid, Date)>, ScheduleStoreError> {
    let mut late = HashMap::<Uuid, BTreeSet<Date>>::new();
    for (person, day) in days {
        late.entry(*person).or_default().insert(*day);
    }
    let all = late.values().flatten();
    let Some((first, last)) = all.clone().min().zip(all.max()) else {
        return Ok(HashSet::new());
    };
    let (first, last) = weeks(*first, *last);
    let people: Vec<Uuid> = late.keys().copied().collect();
    let part_time = PartTime::load(tx, &people, first, last).await?;
    let entries = current(tx, first, last, Some(&people)).await?;
    let mut over = HashSet::new();
    for member in members {
        let Some(late) = late.get(&member.id) else {
            continue;
        };
        let Some((first, last)) = late.first().zip(late.last()) else {
            continue;
        };
        let (mut date, last) = weeks(*first, *last);
        let (mut worked, mut keys) = (Vec::new(), Vec::new());
        while date <= last {
            if let Some(placed) = member.on(date) {
                let (_, plan) = u.day(&placed, &u.layers_for(&placed), date);
                worked.push(regular(&plan, entries.get(&(member.id, date))));
                keys.push(part_time.key(u, &placed, date));
            }
            date += Duration::days(1);
        }
        let overtime = |without: Option<Date>| {
            let days = worked.iter().zip(&keys);
            let days = days.map(|(worked, (date, ..))| match without {
                Some(day) if day == *date => PlannedVsActual::default(),
                _ => *worked,
            });
            let mut days: Vec<_> = days.collect();
            apply(&mut days, &keys, |day| day, |_| true);
            days.iter().map(|day| day.overtime_minutes).sum::<u32>()
        };
        let all = overtime(None);
        let adds = late.iter().filter(|day| overtime(Some(**day)) < all);
        over.extend(adds.map(|day| (member.id, *day)));
    }
    Ok(over)
}

/// A day with the minutes that count toward its week: as recorded, or as planned while nothing is.
/// Work outside the hours of a planned day is overtime by itself, and holiday work is paid as such.
fn regular(plan: &DayPlan, entry: Option<&EntryRead>) -> PlannedVsActual {
    let planned = plan.shift.as_ref().filter(|_| plan.kind == DayKind::Work);
    let planned = planned.map(scheduled);
    let recorded = |e: &&EntryRead| !matches!(e.kind, EntryKind::Void | EntryKind::ClockInOnly);
    let entry = entry.filter(recorded);
    if let Some(hours) = entry.and_then(|e| e.declared) {
        return declared_planned_vs_actual(plan, hours);
    }
    let minutes = match entry.map(|e| (e.kind, Minutes::of(&e.segments))) {
        Some((EntryKind::Absent, _)) => 0,
        Some((EntryKind::Times, _)) if holiday_kind(plan.kind) => 0,
        Some((EntryKind::Times, worked)) => planned.map_or(worked, |p| worked.and(p)).count(),
        // Work done elsewhere counts as planned.
        _ => planned.unwrap_or_default().count(),
    };
    let mut day = PlannedVsActual::default();
    day.buckets[0] = minutes.min(UNSCHEDULED_REGULAR_MINUTES);
    day
}
