// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person's days as the month board evaluates them, beside the clock-ins and clock-outs no
//! record holds yet. Their month, their week and their row of the weekly list read the same days.

use std::collections::{BTreeMap, HashMap};

use console_attendance_application::own_month::{OwnClock, OwnEntry, OwnMonthDay};
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{EntryKind, Mark, evaluate_with_decisions};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::day::{Evaluated, as_shown, counted, plan_read};
use super::decisions::{DayDecisions, DayRecords};
use super::half_leave::covered;
use super::own_decisions::waiting;
use super::roster::Member;
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, PersonDay, lead, person_days};
use crate::AttendanceStoreError;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::OrgModel;
use crate::schedule::universe::{Universe, today_kst};

type Clocks = BTreeMap<Date, OwnClock>;

/// What everyone's days from `range.0` to `range.1` are evaluated from, read once.
pub(crate) struct DaySource {
    universe: Universe,
    pub(super) records: DayRecords,
    settings: RecordSettings,
    rules: FirstRuleMonths,
    pub(crate) part_time: PartTime,
    /// Clock events by the date they belong to.
    clocks: HashMap<Uuid, Clocks>,
    range: (Date, Date),
    pub(crate) today: Date,
}

/// One person's days of the range.
#[derive(Default)]
pub(crate) struct OwnDays {
    /// The days the person was placed on.
    pub evaluated: Vec<PersonDay>,
    /// Those days as the person reads them.
    pub shown: Vec<OwnMonthDay>,
    /// The dates whose time is in no sum, and what each lacks: a record that cannot be counted,
    /// or clock events alone.
    pub uncounted: BTreeMap<Date, Mark>,
    /// Overtime on the recorded days; none without a record, or with one that cannot be counted.
    pub overtime_minutes: Option<u32>,
}

impl DaySource {
    /// `members`: the people of `ids` who are placed, from [`lead`] of the first day on.
    pub async fn load<'m>(
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        model: OrgModel,
        ids: &[Uuid],
        members: impl Iterator<Item = &'m Member>,
        (from, to): (Date, Date),
    ) -> Result<Self, AttendanceStoreError> {
        let lead = lead(from);
        let entities: Vec<_> = members.flat_map(Member::setting_entities).collect();
        Ok(Self {
            universe: Universe::load(tx, model, (lead.year(), to.year())).await?,
            records: DayRecords::load(tx, org, lead, to, ids).await?,
            settings: RecordSettings::load(tx, org, entities).await?,
            rules: FirstRuleMonths::load(tx).await?,
            part_time: PartTime::load(tx, ids, lead, to).await?,
            clocks: clocks(tx, ids, from, to).await?,
            range: (from, to),
            today: today_kst(),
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
        let live = |e: &&EntryRead| e.kind != EntryKind::Void;
        let mut overtime = None;
        for (date, _, day, entry) in &own.evaluated {
            let Some(entry) = entry.as_ref().filter(live) else {
                continue;
            };
            clocks.remove(date);
            if entry.kind == EntryKind::Absent || counted(day, entry) {
                *overtime.get_or_insert(0) += day.planned_vs_actual.overtime_minutes;
            } else if entry.kind != EntryKind::ClockInOnly {
                own.uncounted.insert(*date, Mark::NoSchedule);
            } else if *date != today {
                // Today's is still being worked.
                own.uncounted.insert(*date, Mark::MissingOut);
            }
        }
        // What is left was recorded on a day the person was placed nowhere.
        for date in from.to_julian_day()..=to.to_julian_day() {
            let date = Date::from_julian_day(date).unwrap_or(to);
            let entry = self.records.entries.remove(&(id, date));
            if let Some(entry) = entry.as_ref().filter(live) {
                clocks.remove(&date);
                if entry.kind != EntryKind::Absent {
                    own.uncounted.insert(date, Mark::NoSchedule);
                }
            }
        }
        own.overtime_minutes = overtime.filter(|_| own.uncounted.is_empty());
        let latest = clocks.keys().next_back().copied();
        for (date, clock) in &clocks {
            let open = clock.in_minutes.is_some() && clock.out_minutes.is_none();
            // A night begun yesterday may still be going on.
            let at_work = Some(*date) == latest && *date + Duration::days(1) >= today;
            let mark = if open && !at_work {
                Mark::MissingOut
            } else {
                Mark::NoRecord
            };
            own.uncounted.insert(*date, mark);
        }
        let none = DayDecisions::default();
        let shown = own.evaluated.iter().map(|(date, _, day, entry)| {
            let decisions = self.records.decisions.get(&(id, *date)).unwrap_or(&none);
            let clock = clocks.get(date).copied();
            own_day(*date, day, entry.clone(), clock, decisions, today)
        });
        own.shown = shown.collect();
        Ok(own)
    }
}

/// Each person's first clock-in and last clock-out of each date. What follows a clock-in belongs
/// to its date until the clock-out, so a night's clock-out does not start a day of its own.
async fn clocks(
    tx: &mut Transaction<'_, Postgres>,
    people: &[Uuid],
    from: Date,
    to: Date,
) -> Result<HashMap<Uuid, Clocks>, AttendanceStoreError> {
    let day = Duration::days(1);
    let events: Vec<(Uuid, String, OffsetDateTime, Date)> = sqlx::query_as(
        "SELECT employee_id, kind, occurred_at, work_date FROM employee_attendance_records \
         WHERE employee_id = ANY($1) AND work_date BETWEEN $2 AND $3 \
         ORDER BY employee_id, occurred_at, id",
    )
    .bind(people)
    .bind(from - day)
    .bind(to + day)
    .fetch_all(tx.as_mut())
    .await?;
    let mut people = HashMap::<Uuid, Clocks>::new();
    let mut open: Option<(Uuid, Date)> = None;
    for (person, kind, at, work_date) in events {
        // An open clock-in older than the day before was never clocked out.
        let since = open
            .filter(|(who, date)| *who == person && kind != "CLOCK_IN" && work_date - *date <= day);
        let date = since.map_or(work_date, |(_, date)| date);
        let minutes = (at - crate::week52_boundary(date)?).whole_minutes();
        let minutes = u16::try_from(minutes).ok();
        let clocks = people.entry(person).or_default();
        let clock = clocks.entry(date).or_default();
        match kind.as_str() {
            "CLOCK_IN" => {
                clock.in_minutes = clock.in_minutes.or(minutes);
                clock.out_minutes = None;
                open = Some((person, date));
            }
            "CLOCK_OUT" => {
                clock.out_minutes = minutes;
                open = None;
            }
            _ => {}
        }
    }
    for clocks in people.values_mut() {
        clocks.retain(|date, _| (from..=to).contains(date));
    }
    Ok(people)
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
