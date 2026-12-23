// SPDX-License-Identifier: LicenseRef-Proprietary
//! The signed-in person's own month: the days as the manager's month board evaluates them, and
//! the decisions and corrections made on them.

use std::collections::HashMap;

use console_attendance_application::own_month::{
    OwnAttendanceMonth, OwnEntry, OwnMonthDay, OwnMonthWeek,
};
use console_attendance_application::records_read::EntryRead;
use console_attendance_application::{SelfAttendanceScope, Week52Input, Week52Tone, week52_tone};
use console_attendance_domain::records::{EntryKind, evaluate_with_decisions};
use console_kernel_core::OrgId;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::day::{Evaluated, as_shown, counted, plan_read};
use super::decisions::{DayDecisions, DayRecords};
use super::entries::history;
use super::own_decisions::{approved_minutes, corrections, waiting, windows, with_reasons};
use super::roster::load_members;
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, lead, person_days};
use crate::schedule::org::load_org;
use crate::schedule::read::month_range;
use crate::schedule::universe::{Universe, today_kst};
use crate::self_service::linked_employee_id;
use crate::week52::load_limits;
use crate::{AttendanceStoreError, PgAttendanceStore};

impl PgAttendanceStore {
    /// One month of the linked employee, in whole Monday-to-Sunday weeks. An account with no
    /// placed employee record reads an empty month.
    pub async fn own_month(
        &self,
        scope: SelfAttendanceScope,
        month: String,
    ) -> Result<OwnAttendanceMonth, AttendanceStoreError> {
        let org = OrgId::from_uuid(scope.org_id);
        with_org_snapshot::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let (first, last) = month_range(&month)?;
                let mut own = OwnAttendanceMonth {
                    employee_id: linked_employee_id(tx, scope.user_id).await?,
                    month,
                    days: Vec::new(),
                    weeks: Vec::new(),
                    overtime: Vec::new(),
                    corrections: Vec::new(),
                };
                let Some(employee) = own.employee_id else {
                    return Ok(own);
                };
                let from = monday(first);
                let to = monday(last) + Duration::days(6);
                let lead = lead(from);
                let Some(member) = load_members(tx, lead, to, Some(&[employee])).await?.pop()
                else {
                    return Ok(own);
                };
                let model = load_org(tx).await?;
                let u = Universe::load(tx, model, (lead.year(), to.year())).await?;
                let mut records = DayRecords::load(tx, scope.org_id, lead, to, &[employee]).await?;
                let settings =
                    RecordSettings::load(tx, scope.org_id, member.setting_entities()).await?;
                let rules = FirstRuleMonths::load(tx).await?;
                let part_time = PartTime::load(tx, &[employee], lead, to).await?;
                let today = today_kst();
                let evaluated = person_days(
                    &u,
                    &member,
                    lead,
                    to,
                    &mut records,
                    &settings,
                    today,
                    &part_time,
                    |d| rules.weekly(d),
                )?;
                let none = DayDecisions::default();
                let mut kinds = HashMap::new();
                let mut decided = Vec::new();
                for (date, _, day, entry) in evaluated {
                    if date < from {
                        continue;
                    }
                    let decisions = records.decisions.get(&(employee, date)).unwrap_or(&none);
                    if (first..=last).contains(&date) {
                        kinds.insert(date, day.plan.kind);
                        own.overtime.extend(waiting(date, &day));
                        decided.extend(windows(date, decisions));
                        if decisions.post_minutes.is_some() {
                            let current = entry.as_ref().map(|e| e.id);
                            own.overtime.extend(
                                approved_minutes(tx, scope.org_id, employee, date, current).await?,
                            );
                        }
                    }
                    own.days.push(own_day(date, &day, entry, decisions, today));
                }
                own.overtime
                    .extend(with_reasons(tx, scope.org_id, decided).await?);
                // Undecided first, then the newest decision.
                own.overtime
                    .sort_by_key(|o| o.decided_at.map(std::cmp::Reverse));
                own.corrections = corrections(history(tx, employee, first, last).await?, &kinds);
                own.weeks = weeks(tx, org, employee, (from, to), &own.days, &part_time).await?;
                Ok(own)
            })
        })
        .await
    }
}

/// Each week against its own standard and the statutory maximum in force.
async fn weeks(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
    (from, to): (Date, Date),
    days: &[OwnMonthDay],
    part_time: &PartTime,
) -> Result<Vec<OwnMonthWeek>, AttendanceStoreError> {
    let mut weeks = Vec::new();
    let mut week_start = from;
    while week_start <= to {
        let of_week = days.iter().filter(|d| monday(d.date) == week_start);
        let (n, worked, projected) = of_week.fold((0, 0, 0), |(n, w, p), d| {
            let worked = d.worked_minutes.unwrap_or(0);
            (n + 1, w + worked, p + worked + d.expected_minutes)
        });
        if n > 0 {
            let limits = load_limits(tx.as_mut(), org, week_start).await?;
            weeks.push(OwnMonthWeek {
                week_start,
                worked_minutes: worked,
                projected_minutes: projected,
                standard_minutes: part_time.weekly_minutes(employee, week_start),
                limit_minutes: limits.map(|l| l.danger_hours * 60),
                tone: limits.map_or(Week52Tone::Unknown, |limits| {
                    let input = Week52Input {
                        employee_id: employee,
                        week_start,
                        current_seconds: i64::from(worked) * 60,
                        projected_seconds: i64::from(projected) * 60,
                        acknowledged_at: None,
                    };
                    week52_tone(&input, limits)
                }),
            });
        }
        week_start += Duration::days(7);
    }
    Ok(weeks)
}

fn monday(date: Date) -> Date {
    date - Duration::days(date.weekday().number_days_from_monday().into())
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
        expected_minutes,
        approved_minutes: r.approved,
        planned_overtime_minutes,
        waiting_minutes: r.excess_open,
        marks: day.marks.clone(),
        off_work: day.off_work,
    }
}

/// The minutes a day still holds if it goes as planned, and how many of them are approved
/// overtime: work done elsewhere is recognised as scheduled, so the same rules count it.
// shortcut: approved leave of half a day still counts as a full scheduled day, as on the month
// board; upgrade when the board's day plan carries half days.
fn expected(day: &Evaluated, decisions: &DayDecisions) -> (u32, u32) {
    let kind = day.off_work.is_none().then_some(EntryKind::OutsideWork);
    let (_, r) = evaluate_with_decisions(
        &day.plan,
        kind,
        &[],
        (&decisions.prior, &decisions.post, &[]),
    );
    (
        r.recognised + r.approval_unused,
        r.approved + r.approval_unused,
    )
}
