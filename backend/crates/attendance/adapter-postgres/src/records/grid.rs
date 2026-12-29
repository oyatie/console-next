//! Monthly work roster (A3-grid).

use std::collections::HashMap;

use console_attendance_application::CallerScope;
use console_attendance_application::records_read::{GridCell, GridRow, GridTotals, MonthGrid};
use console_kernel_core::OrgId;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::clocks::{clocks, only_clocked, unrecorded};
use super::day::{add, grid_cell};
use super::decisions::DayRecords;
use super::grid_query::GridQuery;
use super::grid_summary::{load_positions, summarize_month_grid, summarize_work_patterns};
use super::late_clocks::{LateDay, LateDays, late_days, payroll_lock, settle};
use super::own_record::records_alone;
use super::roster::{load_members, own_employee};
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, person_days, weeks};
use super::{BoardAccessFuture, BoardReadTarget, RECORDS_PAGE_LIMIT, once_per_target};
use crate::PgAttendanceStore;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::read::month_range;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{Closes, ScheduleStoreError};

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
                    let (lead, end) = weeks(first, last);
                    let today = today_kst();
                    let org = load_org(tx).await?;
                    let u = Universe::load(tx, org, (lead.year(), end.year())).await?;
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
                    let days: Vec<Date> = (0..=(last - first).whole_days())
                        .map(|i| first + Duration::days(i))
                        .collect();
                    let mut members = Vec::new();
                    // The week counts every day the person worked, whatever the reader may see.
                    let mut whole = HashMap::new();
                    for mut member in load_members(tx, lead, end, None).await? {
                        whole.insert(member.id, member.clone());
                        if !member.restrict_to_grants(&access, first, last)? {
                            continue;
                        }
                        let mut visible = false;
                        for day in &days {
                            if let Some(person) = member.on(*day)
                                && q.takes(&u, &person)
                            {
                                visible = true;
                                break;
                            }
                        }
                        if visible {
                            members.push(member);
                        }
                    }
                    let shown: Vec<_> = members.iter().map(|m| &whole[&m.id]).collect();
                    let mut settings = RecordSettings::default();
                    let mut late =
                        late_days(tx, caller.org_id, &u, &shown, (first, last), &mut settings)
                            .await?;
                    for m in &members {
                        if let Some(days) = late.get_mut(&m.id) {
                            days.retain(|day, _| m.on(*day).is_some());
                        }
                    }
                    // Whoever the last page ended with may no longer be asked for: the place is found
                    // among everybody.
                    let read = q
                        .cursor
                        .and_then(|c| members.iter().position(|m| m.id == c));
                    let read = &members[..read.map_or(0, |last| last + 1)];
                    let start = read.iter().filter(|m| q.asks(late.get(&m.id))).count();
                    members.retain(|m| q.asks(late.get(&m.id)));
                    let total = i64::try_from(members.len()).unwrap_or(i64::MAX);
                    let limit = q.limit.clamp(1, RECORDS_PAGE_LIMIT);
                    let page: Vec<_> = members.into_iter().skip(start).take(limit + 1).collect();
                    let next_cursor = (page.len() > limit).then(|| page[limit - 1].id.to_string());
                    let page = &page[..page.len().min(limit)];
                    let entities = page.iter().flat_map(|m| whole[&m.id].setting_entities());
                    settings.add(tx, caller.org_id, entities).await?;
                    let ids: Vec<Uuid> = page.iter().map(|m| m.id).collect();
                    let mut records = DayRecords::load(tx, caller.org_id, lead, last, &ids).await?;
                    let part_time = PartTime::load(tx, &ids, lead, last).await?;
                    let may_lock = access(BoardReadTarget::PeriodLocks)?;
                    let closes = Closes::shown(tx, first, may_lock).await?;
                    let positions = load_positions(tx, page, &access).await?;
                    let clocks = clocks(tx, &ids, first, last).await?;
                    let mine = page.iter().find(|m| own == Some(m.id));
                    let own_alone = records_alone(tx, &caller, mine, days.iter().copied()).await?;
                    let work_pattern_summary =
                        summarize_work_patterns(&u, page, today.clamp(first, last));
                    let rows = page
                        .iter()
                        .map(|m| {
                            let mut totals = GridTotals::default();
                            let late = late.get(&m.id);
                            let late = |d| late.and_then(|days: &LateDays| days.get(&d));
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
                            .map(|(d, _, mut e, entry)| {
                                let own = m.on(d).filter(|_| moved);
                                let own = own.map(|p| closes.state(d, &[branch_of(&u, &p)]));
                                let own = own.filter(|s| *s != month_state);
                                settle(late(d), own.unwrap_or(month_state), &mut e.marks);
                                add(&mut totals, &e);
                                let clock = clocks.get(&m.id).and_then(|days| days.get(&d));
                                GridCell {
                                    clock_difference: late(d).and_then(LateDay::waiting),
                                    clocked: unrecorded(clock.copied(), entry.as_ref()).is_some(),
                                    ..grid_cell(d, &e, entry.as_ref(), own)
                                }
                            })
                            .collect::<Vec<_>>();
                            totals.decision += only_clocked(&cells, today);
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
                                own: own == Some(m.id) && !own_alone,
                                own_alone: own == Some(m.id) && own_alone,
                                cells,
                                totals,
                                month_state,
                            })
                        })
                        .collect::<Result<Vec<_>, ScheduleStoreError>>()?;
                    let lock = payroll_lock(tx, caller.org_id, &late, (first, last)).await?;
                    let summary = summarize_month_grid(&u, &days, &rows, &late, lock);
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
}
