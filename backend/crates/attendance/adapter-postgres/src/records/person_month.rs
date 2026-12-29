// SPDX-License-Identifier: LicenseRef-Proprietary
//! One person's month: each day as it counts, and its versions.

use std::collections::HashMap;

use console_attendance_application::CallerScope;
use console_attendance_application::records_read::{DayRead, GridTotals, HistoryRow, PersonMonth};
use console_attendance_domain::schedule::DayKind;
use console_kernel_core::OrgId;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::clocks::clocks;
use super::day::{add, as_shown, day_read};
use super::decisions::DayRecords;
use super::entries::history;
use super::late_clocks::{late_days, settle, show_clocks};
use super::roster::load_members;
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, person_days, weeks};
use super::{BoardAccessFuture, BoardReadTarget, once_per_target};
use crate::PgAttendanceStore;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::read::month_range;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{Closes, ScheduleStoreError, codes};

impl PgAttendanceStore {
    pub async fn person_month_with_access<F>(
        &self,
        caller: &CallerScope,
        employee: Uuid,
        month: String,
        load_access: F,
    ) -> Result<PersonMonth, ScheduleStoreError>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        let caller = caller.clone();
        with_org_snapshot::<_, _, ScheduleStoreError>(
            &self.pool,
            OrgId::from_uuid(caller.org_id),
            move |tx| {
                Box::pin(async move {
                    let (first, last) = month_range(&month)?;
                    // The last week of the month may end in the next one.
                    let (lead, until) = weeks(first, last);
                    let today = today_kst();
                    let org = load_org(tx).await?;
                    let u = Universe::load(tx, org, (lead.year(), until.year())).await?;
                    let access = once_per_target(load_access(tx).await?);
                    let mut m = load_members(tx, first, last, Some(&[employee]))
                        .await?
                        .pop()
                        .ok_or(ScheduleStoreError::NotFound(codes::SCOPE_NOT_FOUND))?;
                    // The days the month table shows this reader, and no other.
                    if !m.restrict_to_grants(&access, first, last)? {
                        return Err(ScheduleStoreError::Forbidden);
                    }
                    // A grant over the employee's time does not extend to the
                    // operator who entered it, possibly from a different site.
                    let show_operators = access(BoardReadTarget::Person { workplace: None })?;
                    let mut days = Vec::new();
                    let mut totals = GridTotals::default();
                    let mut branches = Vec::new();
                    let mut records =
                        DayRecords::load(tx, caller.org_id, lead, until, &[employee]).await?;
                    // The week counts every day the person worked, whatever the reader may see.
                    let whole = load_members(tx, lead, until, Some(&[employee]))
                        .await?
                        .pop()
                        .unwrap_or_else(|| m.clone());
                    let mut settings =
                        RecordSettings::load(tx, caller.org_id, whole.setting_entities()).await?;
                    let rules = FirstRuleMonths::load(tx).await?;
                    let part_time = PartTime::load(tx, &[employee], lead, until).await?;
                    let mut late = late_days(
                        tx,
                        caller.org_id,
                        &u,
                        &[&whole],
                        (first, last),
                        &mut settings,
                    )
                    .await?;
                    let late = late.remove(&employee).unwrap_or_default();
                    let may_lock = access(BoardReadTarget::PeriodLocks)?;
                    let closes = Closes::shown(tx, first, may_lock).await?;
                    let mut within = whole.clone();
                    within.restrict_to_grants(&access, lead, until)?;
                    let mut weeks = Vec::new();
                    let mut elsewhere: HashMap<Date, u32> = HashMap::new();
                    for (d, p, mut e, mut entry) in person_days(
                        &u,
                        &whole,
                        lead,
                        until,
                        &mut records,
                        &settings,
                        today,
                        &part_time,
                        |d| rules.weekly(d),
                    )? {
                        let week = u.week_start(&p, d);
                        if within.on(d).is_none() {
                            *elsewhere.entry(week).or_default() +=
                                e.planned_vs_actual.actual_worked_minutes;
                        }
                        if d < first || m.on(d).is_none() {
                            continue;
                        }
                        weeks.push(week);
                        let branch = branch_of(&u, &p);
                        branches.push(branch);
                        let own = closes.state(d, &[branch]);
                        if !show_operators && let Some(entry) = &mut entry {
                            entry.created_by_name.clear();
                        }
                        settle(late.get(&d), own, &mut e.marks);
                        add(&mut totals, &e);
                        days.push(DayRead {
                            month_state: Some(own),
                            ..day_read(d, e, entry)
                        });
                    }
                    let mut clocks = clocks(tx, &[employee], first, last).await?;
                    let clocks = clocks.remove(&employee).unwrap_or_default();
                    show_clocks(&mut days, clocks, late, show_operators);
                    let month_state = closes.state(first, &branches);
                    for (day, week) in days.iter_mut().zip(weeks) {
                        day.week_elsewhere_minutes =
                            elsewhere.get(&week).copied().filter(|minutes| *minutes > 0);
                    }
                    // Each version shows as the day does: a filled break only while unscheduled.
                    let kinds: HashMap<Date, DayKind> =
                        days.iter().map(|d| (d.date, d.plan.kind)).collect();
                    let mut history: Vec<_> = history(tx, employee, first, last)
                        .await?
                        .into_iter()
                        .filter(|(date, _)| show_operators || kinds.contains_key(date))
                        .map(|(date, entry)| HistoryRow {
                            date,
                            entry: match kinds.get(&date) {
                                Some(kind) => as_shown(*kind, entry),
                                None => entry,
                            },
                        })
                        .collect();
                    if !show_operators {
                        for item in &mut history {
                            item.entry.created_by_name.clear();
                        }
                    }
                    Ok(PersonMonth {
                        employee_id: employee,
                        employee_number: m.number.clone(),
                        name: m.name.clone(),
                        month,
                        days,
                        history,
                        totals,
                        provisional: month_state.takes_writes(),
                        month_state,
                    })
                })
            },
        )
        .await
    }
}
