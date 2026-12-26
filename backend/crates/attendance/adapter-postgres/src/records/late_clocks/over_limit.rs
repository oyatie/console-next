// SPDX-License-Identifier: LicenseRef-Proprietary
//! The days on which work as scheduled is overtime all the same: a week past 40 hours, as a rotation
//! may plan it, or past the hours of a part-time contract. Fixed monthly pay does not hold that.

use std::collections::{HashMap, HashSet};

use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{
    EntryKind, Minutes, NIGHT, UNSCHEDULED_REGULAR_MINUTES, declared_planned_vs_actual,
    holiday_kind, scheduled,
};
use console_attendance_domain::schedule::{DayKind, DayPlan};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use crate::records::entries::current;
use crate::records::roster::Member;
use crate::records::weekly_limit::{PartTime, lead};
use crate::schedule::ScheduleStoreError;
use crate::schedule::universe::Universe;

/// Those of `days` past a limit by themselves or with the rest of their week. The rest counts as
/// recorded, and as planned while nothing is recorded: HR may still record it.
///
/// shortcut: leave in the week is not taken off its planned hours, so such a day may be asked
/// about without need. Read the leave of the week here if that happens often.
pub(super) async fn over_limit(
    tx: &mut Transaction<'_, Postgres>,
    u: &Universe,
    members: &[&Member],
    days: &HashSet<(Uuid, Date)>,
) -> Result<HashSet<(Uuid, Date)>, ScheduleStoreError> {
    let dates = || days.iter().map(|(_, day)| *day);
    let Some((first, last)) = dates().min().zip(dates().max()) else {
        return Ok(HashSet::new());
    };
    let (first, last) = (lead(first), last + Duration::days(6));
    let people: HashSet<Uuid> = days.iter().map(|(person, _)| *person).collect();
    let members = members.iter().filter(|m| people.contains(&m.id));
    let members: HashMap<Uuid, &Member> = members.map(|m| (m.id, *m)).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let part_time = PartTime::load(tx, &people, first, last).await?;
    let entries = current(tx, first, last, Some(&people)).await?;
    let mut weeks = HashMap::new();
    let mut over = HashSet::new();
    for &(person, day) in days {
        let placed = members.get(&person).and_then(|m| Some((m, m.on(day)?)));
        let Some((member, placed)) = placed else {
            continue;
        };
        // A day that the reader may not see or did not load is planned like this one.
        let minutes = |date| {
            let placed = member.on(date).unwrap_or_else(|| placed.clone());
            let (_, plan) = u.day(&placed, &u.layers_for(&placed), date);
            regular(&plan, entries.get(&(person, date)))
        };
        let week = u.week_start(&placed, day);
        let limits = part_time.limits(person, week);
        let daily = UNSCHEDULED_REGULAR_MINUTES;
        let daily = limits.daily.map_or(daily, |d| d.min(daily));
        let past_week = *weeks.entry((person, week)).or_insert_with(|| {
            let days = (0..7).map(|n| week + Duration::days(n));
            days.map(|date| minutes(date).min(daily)).sum::<u32>() > limits.weekly
        });
        if past_week || minutes(day) > daily {
            over.insert((person, day));
        }
    }
    Ok(over)
}

/// The minutes of a day that count toward its week, before its own limit: as recorded, or as
/// planned while nothing is. Work outside the hours of a planned day is overtime by itself, and
/// holiday work is paid as such.
fn regular(plan: &DayPlan, entry: Option<&EntryRead>) -> u32 {
    let planned = plan.shift.as_ref().filter(|_| plan.kind == DayKind::Work);
    let planned = planned.map(scheduled);
    let recorded = |e: &&EntryRead| !matches!(e.kind, EntryKind::Void | EntryKind::ClockInOnly);
    let entry = entry.filter(recorded);
    if let Some(hours) = entry.and_then(|e| e.declared) {
        let minutes = declared_planned_vs_actual(plan, hours).buckets;
        return minutes[0] + minutes[NIGHT];
    }
    match entry.map(|e| (e.kind, Minutes::of(&e.segments))) {
        Some((EntryKind::Absent, _)) => 0,
        Some((EntryKind::Times, _)) if holiday_kind(plan.kind) => 0,
        Some((EntryKind::Times, worked)) => planned.map_or(worked, |p| worked.and(p)).count(),
        // Work done elsewhere counts as planned.
        _ => planned.unwrap_or_default().count(),
    }
}
