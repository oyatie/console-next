// SPDX-License-Identifier: LicenseRef-Proprietary
//! The signed-in person's days as the month board evaluates them, beside the clock-ins and
//! clock-outs no record holds yet. Their month and their week read the same days.

use std::collections::{BTreeMap, BTreeSet};

use console_attendance_application::own_month::{OwnClock, OwnEntry, OwnMonthDay};
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{EntryKind, evaluate_with_decisions};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::day::{Evaluated, as_shown, counted, plan_read};
use super::decisions::{DayDecisions, DayRecords};
use super::half_leave::covered;
use super::own_decisions::waiting;
use super::roster::load_members;
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, PersonDay, lead, person_days};
use crate::AttendanceStoreError;
use crate::schedule::org::load_org;
use crate::schedule::universe::Universe;

#[derive(Default)]
pub(super) struct OwnDays {
    /// The days of the range the person was placed on.
    pub evaluated: Vec<PersonDay>,
    /// The decisions, and the entries left on days the person was placed nowhere.
    pub records: DayRecords,
    pub part_time: PartTime,
    /// Clock events by the date they belong to, while no record of that date holds them.
    clocks: BTreeMap<Date, OwnClock>,
}

impl OwnDays {
    pub async fn load(
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        employee: Uuid,
        (from, to): (Date, Date),
        today: Date,
    ) -> Result<Self, AttendanceStoreError> {
        let lead = lead(from);
        let mut own = Self {
            clocks: clocks(tx, employee, from, to).await?,
            ..Self::default()
        };
        let Some(member) = load_members(tx, lead, to, Some(&[employee])).await?.pop() else {
            return Ok(own);
        };
        let model = load_org(tx).await?;
        let u = Universe::load(tx, model, (lead.year(), to.year())).await?;
        own.records = DayRecords::load(tx, org, lead, to, &[employee]).await?;
        let settings = RecordSettings::load(tx, org, member.setting_entities()).await?;
        let rules = FirstRuleMonths::load(tx).await?;
        own.part_time = PartTime::load(tx, &[employee], lead, to).await?;
        own.evaluated = person_days(
            &u,
            &member,
            lead,
            to,
            &mut own.records,
            &settings,
            today,
            &own.part_time,
            |d| rules.weekly(d),
        )?;
        own.evaluated.retain(|(date, ..)| *date >= from);
        for (date, _) in own.recorded(today) {
            own.clocks.remove(&date);
        }
        Ok(own)
    }

    /// Each date with a live record, and whether its time is known: today's is still being worked.
    fn recorded(&self, today: Date) -> Vec<(Date, bool)> {
        let placed = self.evaluated.iter().filter_map(|(date, _, day, entry)| {
            let entry = entry.as_ref().filter(|e| e.kind != EntryKind::Void)?;
            let at_work = *date == today && entry.kind == EntryKind::ClockInOnly;
            let known = at_work || entry.kind == EntryKind::Absent || counted(day, entry);
            Some((*date, known))
        });
        let unplaced = self.records.entries.iter();
        let unplaced = unplaced
            .filter(|(_, e)| e.kind != EntryKind::Void)
            .map(|((_, date), e)| (*date, e.kind == EntryKind::Absent));
        placed.chain(unplaced).collect()
    }

    /// The dates whose time is in no sum: a record that cannot be counted, or clock events alone.
    pub fn uncounted(&self, today: Date) -> BTreeSet<Date> {
        let records = self.recorded(today).into_iter();
        let records = records.filter(|(_, known)| !known).map(|(date, _)| date);
        records.chain(self.clocks.keys().copied()).collect()
    }

    /// The days as the person reads them.
    pub fn shown(&self, employee: Uuid, today: Date) -> Vec<OwnMonthDay> {
        let none = DayDecisions::default();
        let days = self.evaluated.iter().map(|(date, _, day, entry)| {
            let decisions = self.records.decisions.get(&(employee, *date));
            let clock = self.clocks.get(date).copied();
            own_day(
                *date,
                day,
                entry.clone(),
                clock,
                decisions.unwrap_or(&none),
                today,
            )
        });
        days.collect()
    }
}

/// The first clock-in and the last clock-out of each date. What follows a clock-in belongs to its
/// date until the clock-out, so a night's clock-out does not start a day of its own.
async fn clocks(
    tx: &mut Transaction<'_, Postgres>,
    employee: Uuid,
    from: Date,
    to: Date,
) -> Result<BTreeMap<Date, OwnClock>, AttendanceStoreError> {
    let day = Duration::days(1);
    let events: Vec<(String, OffsetDateTime, Date)> = sqlx::query_as(
        "SELECT kind, occurred_at, work_date FROM employee_attendance_records \
         WHERE employee_id = $1 AND work_date BETWEEN $2 AND $3 ORDER BY occurred_at, id",
    )
    .bind(employee)
    .bind(from - day)
    .bind(to + day)
    .fetch_all(tx.as_mut())
    .await?;
    let mut clocks = BTreeMap::<Date, OwnClock>::new();
    let mut open: Option<Date> = None;
    for (kind, at, work_date) in events {
        // An open clock-in older than the day before was never clocked out.
        let since = open.filter(|date| kind != "CLOCK_IN" && work_date - *date <= day);
        let date = since.unwrap_or(work_date);
        let minutes = (at - crate::week52_boundary(date)?).whole_minutes();
        let minutes = u16::try_from(minutes).ok();
        let clock = clocks.entry(date).or_default();
        match kind.as_str() {
            "CLOCK_IN" => {
                clock.in_minutes = clock.in_minutes.or(minutes);
                clock.out_minutes = None;
                open = Some(date);
            }
            "CLOCK_OUT" => {
                clock.out_minutes = minutes;
                open = None;
            }
            _ => {}
        }
    }
    clocks.retain(|date, _| (from..=to).contains(date));
    Ok(clocks)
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
