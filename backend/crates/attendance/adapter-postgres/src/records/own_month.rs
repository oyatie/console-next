// SPDX-License-Identifier: LicenseRef-Proprietary
//! The signed-in person's own month: the days as the manager's month board evaluates them, and
//! the decisions and corrections made on them.

use std::collections::HashMap;

use console_attendance_application::own_month::{OpenShift, OwnAttendanceMonth, OwnMonthWeek};
use console_attendance_application::{
    SelfAttendanceScope, Week52Input, Week52Limits, Week52Tone, week52_tone,
};
use console_attendance_domain::records::{Mark, OpenClockIn};
use console_kernel_core::OrgId;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::clocks::kst;
use super::decisions::DayDecisions;
use super::entries::history;
use super::own_days::{DaySource, OwnDays};
use super::own_decisions::{approved_minutes, corrections, waiting, windows, with_reasons};
use super::roster::load_members;
use super::weekly_limit::weeks;
use crate::schedule::org::load_org;
use crate::schedule::read::month_range;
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
                let range = (monday(first), monday(last) + Duration::days(6));
                let (source, mut read) = load(tx, scope.org_id, employee, range).await?;
                let none = DayDecisions::default();
                let mut kinds = HashMap::new();
                let mut decided = Vec::new();
                for (date, _, day, entry) in &read.evaluated {
                    if !(first..=last).contains(date) {
                        continue;
                    }
                    let decisions = source.records.decisions.get(&(employee, *date));
                    let decisions = decisions.unwrap_or(&none);
                    kinds.insert(*date, day.plan.kind);
                    own.overtime.extend(waiting(*date, day, decisions));
                    decided.extend(windows(*date, decisions));
                    if decisions.post_minutes.is_some() {
                        let current = entry.as_ref().map(|e| e.id);
                        own.overtime.extend(
                            approved_minutes(tx, scope.org_id, employee, *date, current).await?,
                        );
                    }
                }
                own.overtime
                    .extend(with_reasons(tx, scope.org_id, decided).await?);
                // Undecided first, then the newest decision.
                own.overtime
                    .sort_by_key(|o| o.decided_at.map(std::cmp::Reverse));
                own.corrections = corrections(history(tx, employee, first, last).await?, &kinds);
                let mut week_start = range.0;
                while week_start <= range.1 {
                    let end = week_start + Duration::days(7);
                    let shown = read.shown.iter().map(|d| &d.date);
                    let mut dates = shown.chain(read.uncounted.keys());
                    if dates.any(|date| (week_start..end).contains(date)) {
                        let limits = load_limits(tx.as_mut(), org, week_start).await?;
                        own.weeks
                            .push(week(&source, employee, &read, week_start, limits));
                    }
                    week_start = end;
                }
                own.days = std::mem::take(&mut read.shown);
                Ok(own)
            })
        })
        .await
    }
}

async fn load(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    range: (Date, Date),
) -> Result<(DaySource, OwnDays), AttendanceStoreError> {
    let model = load_org(tx).await?;
    let (first, last) = weeks(range.0, range.1);
    let members = load_members(tx, first, last, Some(&[employee])).await?;
    let mut source = DaySource::load(tx, org, model, &[employee], members.iter(), range).await?;
    let days = source.person(employee, members.first())?;
    Ok((source, days))
}

/// Where the clock-in nothing closed yet stands, whatever is recorded for its day since; none once
/// they have clocked out.
pub async fn open_shift(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
) -> Result<Option<OpenShift>, AttendanceStoreError> {
    let open: Option<(OffsetDateTime, Date)> = sqlx::query_as(
        "SELECT i.occurred_at, i.work_date FROM ( \
           SELECT state_after FROM employee_attendance_records WHERE employee_id = $1 \
           ORDER BY occurred_at DESC, created_at DESC, id DESC LIMIT 1) latest \
         CROSS JOIN LATERAL ( \
           SELECT occurred_at, work_date FROM employee_attendance_records \
           WHERE employee_id = $1 AND kind = 'CLOCK_IN' \
           ORDER BY occurred_at DESC, created_at DESC, id DESC LIMIT 1) i \
         WHERE latest.state_after <> 'OFF_DUTY'",
    )
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some((at, work_date)) = open else {
        return Ok(None);
    };
    let (source, days) = load(tx, org, employee, (work_date, work_date)).await?;
    let placed = days.evaluated.iter().find(|(date, ..)| *date == work_date);
    let placed = placed.map(|(_, person, day, _)| (person, day));
    let clock_in = u16::try_from(kst(at).1).unwrap_or_default();
    let stands = source.stands(employee, work_date, placed, clock_in)?;
    let mark = days.uncounted.get(&work_date).map(|day| day.mark);
    Ok(Some(OpenShift {
        work_date,
        missing_out: stands != OpenClockIn::AtWork && mark == Some(Mark::MissingOut),
        over: stands == OpenClockIn::Over,
    }))
}

/// The week from `week_start` alone, for the reads that show nothing but its totals.
pub(crate) async fn own_week(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
    week_start: Date,
) -> Result<OwnMonthWeek, AttendanceStoreError> {
    let range = (week_start, week_start + Duration::days(6));
    let (source, days) = load(tx, *org.as_uuid(), employee, range).await?;
    let limits = load_limits(tx.as_mut(), org, week_start).await?;
    Ok(week(&source, employee, &days, week_start, limits))
}

/// A week against the person's own standard and `limits`, those in force on its Monday.
pub(crate) fn week(
    source: &DaySource,
    employee: Uuid,
    read: &OwnDays,
    week_start: Date,
    limits: Option<Week52Limits>,
) -> OwnMonthWeek {
    let end = week_start + Duration::days(7);
    let days = || {
        let days = read.shown.iter();
        days.filter(|d| (week_start..end).contains(&d.date))
    };
    let worked = days().filter_map(|d| d.worked_minutes).sum::<u32>();
    let projected = worked + days().map(|d| d.expected_minutes).sum::<u32>();
    // The contract in force on the first day the person was placed on.
    let first = days().next().map_or(week_start, |d| d.date);
    let standard = source.part_time.weekly_minutes(employee, first);
    let limits = limits.map(|l| l.for_contract(standard));
    let tone_of = |projected: u32| {
        let Some(limits) = limits else {
            return Week52Tone::Unknown;
        };
        let input = Week52Input {
            employee_id: employee,
            week_start,
            current_seconds: i64::from(worked) * 60,
            projected_seconds: i64::from(projected) * 60,
            acknowledged_at: None,
        };
        week52_tone(&input, limits)
    };
    // Today is projected as planned; a past day not counted yet could still take the week over.
    let past = || {
        read.uncounted
            .range(week_start..source.today.min(end).max(week_start))
    };
    let clocked = past()
        .map(|(_, day)| day.clock.clocked_minutes)
        .sum::<u32>();
    let mut tone = tone_of(projected);
    if tone == Week52Tone::Ok && past().next().is_some() {
        // Clocked time nobody counted warns; only counted time puts the week in danger.
        tone = match tone_of(projected + clocked) {
            Week52Tone::Warn | Week52Tone::Danger => Week52Tone::Warn,
            _ => Week52Tone::Unknown,
        };
    }
    OwnMonthWeek {
        week_start,
        worked_minutes: worked,
        projected_minutes: projected,
        standard_minutes: standard,
        limit_minutes: limits.map(|l| l.danger_minutes),
        uncounted_days: read.uncounted.range(week_start..end).map(|_| 1).sum(),
        clocked_minutes: clocked,
        tone,
    }
}

fn monday(date: Date) -> Date {
    date - Duration::days(date.weekday().number_days_from_monday().into())
}
