// SPDX-License-Identifier: LicenseRef-Proprietary
//! The signed-in person's own month: the days as the manager's month board evaluates them, and
//! the decisions and corrections made on them.

use std::collections::HashMap;

use console_attendance_application::own_month::{OwnAttendanceMonth, OwnMonthWeek};
use console_attendance_application::{
    SelfAttendanceScope, Week52Input, Week52Limits, Week52Tone, week52_tone,
};
use console_kernel_core::OrgId;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::decisions::DayDecisions;
use super::entries::history;
use super::own_days::{DaySource, OwnDays};
use super::own_decisions::{approved_minutes, corrections, waiting, windows, with_reasons};
use super::roster::load_members;
use super::weekly_limit::lead;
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
    let members = load_members(tx, lead(range.0), range.1, Some(&[employee])).await?;
    let mut source = DaySource::load(tx, org, model, &[employee], members.iter(), range).await?;
    let days = source.person(employee, members.first())?;
    Ok((source, days))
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
    let tone = limits.map_or(Week52Tone::Unknown, |limits| {
        let input = Week52Input {
            employee_id: employee,
            week_start,
            current_seconds: i64::from(worked) * 60,
            projected_seconds: i64::from(projected) * 60,
            acknowledged_at: None,
        };
        week52_tone(&input, limits)
    });
    let uncounted = || read.uncounted.range(week_start..end);
    // Today is projected as planned; a past day not counted yet could still take the week over.
    let missing = uncounted().any(|(date, _)| *date < source.today);
    OwnMonthWeek {
        week_start,
        worked_minutes: worked,
        projected_minutes: projected,
        standard_minutes: standard,
        limit_minutes: limits.map(|l| l.danger_minutes),
        uncounted_days: uncounted().map(|_| 1).sum(),
        tone: if missing && tone == Week52Tone::Ok {
            Week52Tone::Unknown
        } else {
            tone
        },
    }
}

fn monday(date: Date) -> Date {
    date - Duration::days(date.weekday().number_days_from_monday().into())
}
