// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person's days as the month board evaluates them, beside the clock-ins and clock-outs no
//! record holds yet. Their month, their week and their row of the weekly list read the same days.

use std::collections::{BTreeMap, HashMap};

use console_attendance_application::UncountedDay;
use console_attendance_application::own_month::{OwnClock, OwnEntry, OwnKept, OwnMonthDay};
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{
    EntryKind, Mark, OpenClockIn, evaluate_with_decisions, open_clock_in,
};
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::clocks::{Clocks, clocks, kst};
use super::day::{Evaluated, as_shown, counted, plan_read};
use super::decisions::{DayDecisions, DayRecords};
use super::half_leave::covered;
use super::late_clocks::{LateDay, LateDays, late_days};
use super::own_decisions::waiting;
use super::roster::Member;
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, PersonDay, lead, person_days, weeks};
use crate::AttendanceStoreError;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::{OrgModel, Person};
use crate::schedule::universe::Universe;

/// What everyone's days from `range.0` to `range.1` are evaluated from, read once.
pub(crate) struct DaySource {
    universe: Universe,
    pub(super) records: DayRecords,
    settings: RecordSettings,
    rules: FirstRuleMonths,
    pub(crate) part_time: PartTime,
    /// Clock events by the date they belong to.
    clocks: HashMap<Uuid, Clocks>,
    /// Those of the days clocked after a close that no record has taken in.
    late: HashMap<Uuid, LateDays>,
    range: (Date, Date),
    pub(crate) today: Date,
    /// The minute of today it is now.
    minute: i64,
}

/// One person's days of the range.
#[derive(Default)]
pub(crate) struct OwnDays {
    /// The days the person was placed on.
    pub evaluated: Vec<PersonDay>,
    /// Those days as the person reads them.
    pub shown: Vec<OwnMonthDay>,
    /// The days whose time is in no sum: a record that cannot be counted, or clock events alone.
    pub uncounted: BTreeMap<Date, UncountedDay>,
    /// Overtime on the recorded days; none without a record, or with one that cannot be counted.
    pub overtime_minutes: Option<u32>,
}

impl DaySource {
    /// `members`: the people of `ids` who are placed, over the [`weeks`] of the days.
    pub async fn load<'m>(
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        model: OrgModel,
        ids: &[Uuid],
        members: impl Iterator<Item = &'m Member>,
        (from, to): (Date, Date),
    ) -> Result<Self, AttendanceStoreError> {
        let (lead, end) = weeks(from, to);
        // The company's own settings too, for a day the person was placed nowhere.
        let members: Vec<_> = members.collect();
        let entities = members.iter().flat_map(|m| m.setting_entities());
        let entities: Vec<_> = entities.chain([None]).collect();
        let (today, minute) = kst(OffsetDateTime::now_utc());
        let universe = Universe::load(tx, model, (lead.year(), end.year())).await?;
        let mut settings = RecordSettings::load(tx, org, entities).await?;
        Ok(Self {
            late: late_days(tx, org, &universe, &members, (from, to), &mut settings).await?,
            universe,
            records: DayRecords::load(tx, org, lead, to, ids).await?,
            settings,
            rules: FirstRuleMonths::load(tx).await?,
            part_time: PartTime::load(tx, ids, lead, to).await?,
            clocks: clocks(tx, ids, from, to).await?,
            range: (from, to),
            today,
            minute,
        })
    }

    /// Takes one person's days out of the source.
    pub fn person(
        &mut self,
        id: Uuid,
        member: Option<&Member>,
    ) -> Result<OwnDays, ScheduleStoreError> {
        let ((from, to), today) = (self.range, self.today);
        let mut own = OwnDays::default();
        if let Some(member) = member {
            own.evaluated = person_days(
                &self.universe,
                member,
                lead(from),
                to,
                &mut self.records,
                &self.settings,
                today,
                &self.part_time,
                |d| self.rules.weekly(d),
            )?;
            own.evaluated.retain(|(date, ..)| *date >= from);
        }
        let mut clocks = self.clocks.remove(&id).unwrap_or_default();
        let late = self.late.remove(&id).unwrap_or_default();
        let live = |e: &&EntryRead| e.kind != EntryKind::Void;
        let mut overtime = None;
        for (date, person, day, entry) in &own.evaluated {
            let Some(entry) = entry.as_ref().filter(live) else {
                continue;
            };
            clocks.remove(date);
            let left = late.get(date).map(|l| l.clock);
            let left = left.filter(|c| c.out_minutes.is_some());
            let mark = if entry.kind == EntryKind::Absent || counted(day, entry) {
                *overtime.get_or_insert(0) += day.planned_vs_actual.overtime_minutes;
                continue;
            } else if entry.kind != EntryKind::ClockInOnly {
                Mark::NoSchedule
            } else if left.is_some() {
                Mark::NoRecord
            } else {
                let clock_in = entry.segments.first().map_or(0, |s| s.start);
                match self.stands(id, *date, Some((person, day)), clock_in)? {
                    // Today's is still being worked, and projected as planned.
                    OpenClockIn::AtWork if *date == today => continue,
                    OpenClockIn::AtWork => Mark::NoRecord,
                    _ => Mark::MissingOut,
                }
            };
            let clock = left.unwrap_or_else(|| recorded_clock(entry));
            own.uncounted.insert(*date, uncounted(*date, mark, clock));
        }
        // What is left was recorded on a day the person was placed nowhere.
        for date in from.to_julian_day()..=to.to_julian_day() {
            let date = Date::from_julian_day(date).unwrap_or(to);
            let entry = self.records.entries.remove(&(id, date));
            if let Some(entry) = entry.as_ref().filter(live) {
                clocks.remove(&date);
                if entry.kind != EntryKind::Absent {
                    let day = uncounted(date, Mark::NoSchedule, recorded_clock(entry));
                    own.uncounted.insert(date, day);
                }
            }
        }
        own.overtime_minutes = overtime.filter(|_| own.uncounted.is_empty());
        let latest = clocks.keys().next_back().copied();
        for (date, clock) in &clocks {
            let mut mark = Mark::NoRecord;
            let open = clock.again_minutes.or(clock.in_minutes);
            if let (Some(clock_in), None) = (open, clock.out_minutes) {
                let placed = own.evaluated.iter().find(|(d, ..)| d == date);
                let placed = placed.map(|(_, person, day, _)| (person, day));
                let mut stands = self.stands(id, *date, placed, clock_in)?;
                // Clocked in again since: this one was never closed.
                if Some(*date) != latest {
                    stands = OpenClockIn::Over;
                }
                if stands != OpenClockIn::AtWork {
                    mark = Mark::MissingOut;
                }
            }
            own.uncounted.insert(*date, uncounted(*date, mark, *clock));
        }
        let none = DayDecisions::default();
        let shown = own.evaluated.iter().map(|(date, _, day, entry)| {
            let decisions = self.records.decisions.get(&(id, *date)).unwrap_or(&none);
            let late = late.get(date);
            let clock = clocks.get(date).copied().or(late.map(|l| l.clock));
            let missing_out = own.uncounted.get(date).map(|d| d.mark) == Some(Mark::MissingOut);
            let stands = late.and_then(LateDay::waiting);
            let stands = stands.filter(|late| !late.owed && late.entry_id.is_some());
            OwnMonthDay {
                missing_out,
                waits_for_hr: late.is_some_and(LateDay::owed),
                kept: late.and_then(|l| l.kept.as_ref()).map(|kept| OwnKept {
                    left_out_minutes: kept.left_out_minutes,
                }),
                left_out_minutes: stands.map(|late| late.left_out_minutes.unwrap_or(0)),
                ..own_day(*date, day, entry.clone(), clock, decisions, today)
            }
        });
        own.shown = shown.collect();
        Ok(own)
    }

    /// Where a clock-in of `date` with no clock-out stands now, by the plan of the day.
    pub(super) fn stands(
        &self,
        id: Uuid,
        date: Date,
        placed: Option<(&Person, &Evaluated)>,
        clock_in: u16,
    ) -> Result<OpenClockIn, ScheduleStoreError> {
        let entity = placed.and_then(|(person, _)| person.legal_entity_id);
        let shift = placed.and_then(|(_, day)| day.plan.shift.as_ref());
        let decisions = self.records.decisions.get(&(id, date)).into_iter();
        let approved = decisions.flat_map(|d| &d.prior).map(|w| w.end);
        Ok(open_clock_in(
            clock_in,
            shift.map(|s| s.end).into_iter().chain(approved).max(),
            self.settings.for_entity(entity)?.long_span_minutes,
            (self.today - date).whole_minutes() + self.minute,
        ))
    }
}

fn uncounted(date: Date, mark: Mark, clock: OwnClock) -> UncountedDay {
    UncountedDay { date, mark, clock }
}

/// A record's own times, while nothing counts them.
fn recorded_clock(entry: &EntryRead) -> OwnClock {
    let (first, last) = (entry.segments.first(), entry.segments.last());
    let closed = entry.kind != EntryKind::ClockInOnly;
    OwnClock {
        in_minutes: first.map(|s| s.start),
        out_minutes: last.filter(|_| closed).map(|s| s.end),
        clocked_minutes: entry
            .segments
            .iter()
            .filter(|_| closed) // a clock-in alone is stored one minute long
            .map(|s| u32::from(s.end - s.start))
            .sum(),
        again_minutes: None,
    }
}

pub(super) fn own_entry(entry: EntryRead) -> OwnEntry {
    OwnEntry {
        kind: entry.kind,
        segments: entry.segments,
        declared: entry.declared,
        break_minutes: entry.break_minutes,
    }
}

fn own_day(
    date: Date,
    day: &Evaluated,
    entry: Option<EntryRead>,
    clock: Option<OwnClock>,
    decisions: &DayDecisions,
    today: Date,
) -> OwnMonthDay {
    let entry = entry.filter(|e| e.kind != EntryKind::Void);
    let r = day.recognition;
    let to_come = date >= today
        && entry
            .as_ref()
            .is_none_or(|e| e.kind == EntryKind::ClockInOnly);
    let (expected_minutes, planned_overtime_minutes) = if to_come {
        expected(day, decisions)
    } else {
        (0, 0)
    };
    OwnMonthDay {
        date,
        plan: plan_read(&day.plan),
        worked_minutes: entry
            .as_ref()
            .filter(|e| counted(day, e))
            .map(|_| r.recognised),
        entry: entry.map(|e| own_entry(as_shown(day.plan.kind, e))),
        clock,
        expected_minutes,
        approved_minutes: r.approved,
        planned_overtime_minutes,
        waiting_minutes: waiting(date, day, decisions).map_or(0, |w| w.minutes),
        marks: day.marks.clone(),
        missing_out: false,
        waits_for_hr: false,
        kept: None,
        left_out_minutes: None,
        off_work: day.off_work,
        half_leave: day.half_leave.clone(),
    }
}

/// The minutes a day still holds if it goes as planned, and how many of them are approved
/// overtime: work done elsewhere is recognised as scheduled, so the same rules count it.
fn expected(day: &Evaluated, decisions: &DayDecisions) -> (u32, u32) {
    let kind = day.off_work.is_none().then_some(EntryKind::OutsideWork);
    let (_, r) = evaluate_with_decisions(
        &day.plan,
        kind,
        &[],
        (&decisions.prior, &decisions.post, &[]),
    );
    (
        r.recognised - covered(&day.half_leave, r.regular) + r.approval_unused,
        r.approved + r.approval_unused,
    )
}
