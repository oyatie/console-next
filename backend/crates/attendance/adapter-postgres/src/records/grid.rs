//! Monthly work roster (A3-grid) and one person's month (A7-card).

use std::collections::HashMap;

use console_attendance_application::CallerScope;
use console_attendance_application::records_read::{
    GridRow, GridTotals, HistoryRow, MonthGrid, PersonMonth,
};
use console_attendance_domain::records::EntryKind;
use console_attendance_domain::schedule::DayKind;
use console_kernel_core::OrgId;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::clocks::clocks;
use super::day::{add, as_shown, day_read, grid_cell};
use super::decisions::DayRecords;
use super::entries::history;
use super::grid_summary::{load_positions, summarize_month_grid, summarize_work_patterns};
use super::roster::{load_members, own_employee};
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, lead, person_days};
use super::{BoardAccessFuture, BoardReadTarget, RECORDS_PAGE_LIMIT, once_per_target};
use crate::PgAttendanceStore;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::read::month_range;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{Closes, ScheduleStoreError, codes};

#[derive(Debug, Clone, Default)]
pub struct GridQuery {
    pub month: String,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    pub cursor: Option<Uuid>,
    pub limit: usize,
}

impl PgAttendanceStore {
    pub async fn month_grid_with_access<F>(
        &self,
        caller: &CallerScope,
        q: GridQuery,
        load_access: F,
    ) -> Result<MonthGrid, ScheduleStoreError>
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
                    let (first, last) = month_range(&q.month)?;
                    let lead = lead(first);
                    let today = today_kst();
                    let org = load_org(tx).await?;
                    let u = Universe::load(tx, org, (lead.year(), first.year())).await?;
                    let rules = FirstRuleMonths::load(tx).await?;
                    let access = once_per_target(load_access(tx).await?);
                    super::authorize_filters(
                        &u,
                        q.legal_entity_id,
                        q.workplace_id,
                        q.unit_id,
                        &access,
                    )?;
                    let own = own_employee(tx, caller.user_id).await?;
                    // A person belongs to the page when placed in scope on some day of the month.
                    let in_scope =
                        |p: &crate::schedule::org::Person| -> Result<_, ScheduleStoreError> {
                            Ok(q.legal_entity_id
                                .is_none_or(|e| p.legal_entity_id == Some(e))
                                && q.workplace_id.is_none_or(|w| p.workplace_id == Some(w))
                                && q.unit_id.is_none_or(|x| {
                                    p.unit.is_some_and(|unit| {
                                        u.org.chain(unit).iter().any(|(c, _)| *c == x)
                                    })
                                }))
                        };
                    let days: Vec<Date> = (0..=(last - first).whole_days())
                        .map(|i| first + Duration::days(i))
                        .collect();
                    let mut members = Vec::new();
                    // The week counts every day the person worked, whatever the reader may see.
                    let mut whole = HashMap::new();
                    for mut member in load_members(tx, lead, last, None).await? {
                        whole.insert(member.id, member.clone());
                        if !member.restrict_to_grants(&access, first, last)? {
                            continue;
                        }
                        let mut visible = false;
                        for day in &days {
                            if let Some(person) = member.on(*day)
                                && in_scope(&person)?
                            {
                                visible = true;
                                break;
                            }
                        }
                        if visible {
                            members.push(member);
                        }
                    }
                    let total = i64::try_from(members.len()).unwrap_or(i64::MAX);
                    let start = q
                        .cursor
                        .and_then(|c| members.iter().position(|m| m.id == c).map(|i| i + 1))
                        .unwrap_or(0);
                    let limit = q.limit.clamp(1, RECORDS_PAGE_LIMIT);
                    let page: Vec<_> = members.into_iter().skip(start).take(limit + 1).collect();
                    let next_cursor = (page.len() > limit).then(|| page[limit - 1].id.to_string());
                    let page = &page[..page.len().min(limit)];
                    let settings = RecordSettings::load(
                        tx,
                        caller.org_id,
                        page.iter().flat_map(|m| whole[&m.id].setting_entities()),
                    )
                    .await?;
                    let ids: Vec<Uuid> = page.iter().map(|m| m.id).collect();
                    let mut records = DayRecords::load(tx, caller.org_id, lead, last, &ids).await?;
                    let part_time = PartTime::load(tx, &ids, lead, last).await?;
                    let may_lock = access(BoardReadTarget::PeriodLocks)?;
                    let closes = Closes::shown(tx, first, may_lock).await?;
                    let positions = load_positions(tx, page, &access).await?;
                    let work_pattern_summary =
                        summarize_work_patterns(&u, page, today.clamp(first, last));
                    let rows = page
                        .iter()
                        .map(|m| {
                            let mut totals = GridTotals::default();
                            let branches: Vec<_> = days
                                .iter()
                                .filter_map(|d| m.on(*d).map(|p| branch_of(&u, &p)))
                                .collect();
                            let month_state = closes.state(first, &branches);
                            let moved = branches.windows(2).any(|w| w[0] != w[1]);
                            let cells = person_days(
                                &u,
                                &whole[&m.id],
                                lead,
                                last,
                                &mut records,
                                &settings,
                                today,
                                &part_time,
                                |d| rules.weekly(d),
                            )?
                            .into_iter()
                            .filter(|x| x.0 >= first && m.on(x.0).is_some())
                            .map(|(d, _, e, entry)| {
                                add(&mut totals, &e);
                                let own = m.on(d).filter(|_| moved);
                                let own = own.map(|p| closes.state(d, &[branch_of(&u, &p)]));
                                grid_cell(d, &e, entry.as_ref(), own.filter(|s| *s != month_state))
                            })
                            .collect();
                            // The department they had on the row's days, which another may have since.
                            let shown = m.on(today.clamp(first, last));
                            let shown =
                                shown.or_else(|| days.iter().rev().find_map(|day| m.on(*day)));
                            Ok(GridRow {
                                employee_id: m.id,
                                employee_number: m.number.clone(),
                                name: m.name.clone(),
                                unit_name: shown
                                    .and_then(|p| p.unit)
                                    .and_then(|x| u.org.units.get(&x))
                                    .map(|x| x.name.clone()),
                                position: positions.get(&m.id).cloned(),
                                own: own == Some(m.id),
                                cells,
                                totals,
                                month_state,
                            })
                        })
                        .collect::<Result<Vec<_>, ScheduleStoreError>>()?;
                    let summary = summarize_month_grid(&u, &days, &rows);
                    Ok(MonthGrid {
                        month: q.month,
                        rows,
                        people_total: total,
                        next_cursor,
                        work_pattern_summary,
                        summary: Some(summary),
                    })
                })
            },
        )
        .await
    }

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
                    let until = last + Duration::days(6);
                    let today = today_kst();
                    let org = load_org(tx).await?;
                    let u = Universe::load(tx, org, (first.year() - 1, until.year())).await?;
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
                    let lead = lead(first);
                    let mut records =
                        DayRecords::load(tx, caller.org_id, lead, until, &[employee]).await?;
                    // The week counts every day the person worked, whatever the reader may see.
                    let whole = load_members(tx, lead, until, Some(&[employee]))
                        .await?
                        .pop()
                        .unwrap_or_else(|| m.clone());
                    let settings =
                        RecordSettings::load(tx, caller.org_id, whole.setting_entities()).await?;
                    let rules = FirstRuleMonths::load(tx).await?;
                    let part_time = PartTime::load(tx, &[employee], lead, until).await?;
                    let mut within = whole.clone();
                    within.restrict_to_grants(&access, lead, until)?;
                    let mut weeks = Vec::new();
                    let mut elsewhere: HashMap<Date, u32> = HashMap::new();
                    for (d, p, e, mut entry) in person_days(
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
                        branches.push(branch_of(&u, &p));
                        if !show_operators && let Some(entry) = &mut entry {
                            entry.created_by_name.clear();
                        }
                        add(&mut totals, &e);
                        days.push(day_read(d, e, entry));
                    }
                    let mut clocks = clocks(tx, &[employee], first, last).await?;
                    let mut clocks = clocks.remove(&employee).unwrap_or_default();
                    let may_lock = access(BoardReadTarget::PeriodLocks)?;
                    let closes = Closes::shown(tx, first, may_lock).await?;
                    let month_state = closes.state(first, &branches);
                    for (day, week) in days.iter_mut().zip(weeks) {
                        day.week_elsewhere_minutes =
                            elsewhere.get(&week).copied().filter(|minutes| *minutes > 0);
                    }
                    for (day, branch) in days.iter_mut().zip(branches) {
                        day.month_state = Some(closes.state(day.date, &[branch]));
                        let clock = clocks.remove(&day.date);
                        let entry = day.entry.as_ref();
                        day.clock =
                            clock.filter(|_| entry.is_none_or(|e| e.kind == EntryKind::Void));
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
