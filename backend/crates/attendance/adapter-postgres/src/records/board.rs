//! Daily · Simple (A1-day): the partition ledger, then workplace › department groups with
//! issue rows first and clean rows folded. Groups follow the chart's order
//! (workplace, then its departments in their stored order), never the name.

use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    pin::Pin,
};

use console_attendance_application::CallerScope;
use console_attendance_application::records_read::{
    BoardGroup, BoardRow, DayBoard, DayRead, IssueGroup, Ledger, MarkCounts,
};
use console_attendance_domain::records::{EntryKind, Mark};
use console_attendance_domain::schedule::{DayKind, Level};
use console_kernel_core::OrgId;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::board_ledger::{Counted, classify};
use super::day::{count, day_read};
use super::decisions::DayRecords;
use super::roster::{load_members, own_employee};
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, lead, person_days};
use crate::PgAttendanceStore;
use crate::schedule::org::{OrgModel, Person, load_org};
use crate::schedule::preview::branch_of;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{Closes, ScheduleStoreError};

/// The people a group folds, none of them with a mark, by why there is nothing to do for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folded {
    ClockedIn,
    /// Nothing recorded yet on a day that is not over.
    Waiting,
    Others,
}

#[derive(Debug, Clone, Default)]
pub struct BoardQuery {
    pub date: Option<Date>,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    pub issues_only: bool,
    pub no_schedule_only: bool,
    pub all_rows: bool,
    /// Only the folded people of the one group of `workplace_id` and `unit_id` that are in this part;
    /// without `unit_id`, its people without a department.
    pub folded: Option<Folded>,
    pub mark: Option<Mark>,
    pub cursor: Option<Uuid>,
    pub limit: Option<usize>,
}

/// Authorization port: the REST face loads Cedar facts inside this read transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoardReadTarget {
    Scope(Level, Uuid),
    Person { workplace: Option<Uuid> },
    Department { unit: Uuid, workplace: Uuid },
}
pub type BoardReadAccess =
    Box<dyn Fn(BoardReadTarget) -> Result<bool, ScheduleStoreError> + Send + Sync>;
pub type BoardAccessFuture<'a> =
    Pin<Box<dyn Future<Output = Result<BoardReadAccess, ScheduleStoreError>> + Send + 'a>>;

/// Decides each distinct target once. A read asks per person and per day, and the answer (a
/// Cedar evaluation in the REST face) is the same for every row that shares a target, so the
/// cost follows the workplaces in reach rather than the tenant's people.
pub(crate) fn once_per_target(access: BoardReadAccess) -> BoardReadAccess {
    let decided = std::sync::Mutex::new(std::collections::HashMap::new());
    Box::new(move |target| {
        let known = decided
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&target)
            .copied();
        if let Some(allowed) = known {
            return Ok(allowed);
        }
        let allowed = access(target)?;
        decided
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(target, allowed);
        Ok(allowed)
    })
}

pub(crate) fn group_name(org: &OrgModel, p: &Person) -> String {
    let site = p
        .workplace_id
        .and_then(|w| org.workplaces.get(&w))
        .map(|w| w.name.clone())
        .unwrap_or_default();
    let mut path: Vec<String> = p
        .unit
        .map(|u| {
            org.chain(u)
                .iter()
                .rev()
                .filter_map(|(id, _)| org.held_unit(*id).map(|x| x.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    path.insert(0, site);
    path.join(" › ")
}

/// The day's live entry is hours without clock times.
pub(super) fn declared(day: &DayRead) -> bool {
    day.entry
        .as_ref()
        .is_some_and(|e| e.kind == EntryKind::Declared)
}

impl PgAttendanceStore {
    pub async fn day_board_with_access<F>(
        &self,
        caller: &CallerScope,
        q: BoardQuery,
        load_access: F,
    ) -> Result<DayBoard, ScheduleStoreError>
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
                    let today = today_kst();
                    let date = q.date.unwrap_or(today - time::Duration::days(1));
                    let org = load_org(tx).await?;
                    let lead = lead(date);
                    let u = Universe::load(tx, org, (lead.year(), date.year())).await?;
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
                    let first = date
                        .replace_day(1)
                        .map_err(|_| ScheduleStoreError::Corrupt("board month"))?;
                    let from = first.min(lead);
                    let mut members = Vec::new();
                    // The week counts every day the person worked, whatever the reader may see.
                    let mut whole = HashMap::new();
                    for mut member in load_members(tx, from, date, None).await? {
                        whole.insert(member.id, member.clone());
                        if member.restrict_to_grants(&access, first, date, false)? {
                            members.push(member);
                        }
                    }
                    let permitted = |p: &Person| -> Result<bool, ScheduleStoreError> {
                        if !(q
                            .legal_entity_id
                            .is_none_or(|e| p.legal_entity_id == Some(e))
                            && q.workplace_id.is_none_or(|w| p.workplace_id == Some(w))
                            && (!q.no_schedule_only
                                || q.unit_id.is_none_or(|unit| {
                                    p.unit.is_some_and(|id| {
                                        u.org.chain(id).iter().any(|(id, _)| *id == unit)
                                    })
                                })))
                        {
                            return Ok(false);
                        }
                        // The membership timeline was already trimmed to authorized days.
                        Ok(true)
                    };
                    let mut people = Vec::new();
                    for p in members.iter().filter_map(|m| m.on(date)) {
                        if permitted(&p)? {
                            people.push(p);
                        }
                    }
                    let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
                    let settings = RecordSettings::load(
                        tx,
                        caller.org_id,
                        members.iter().flat_map(|m| whole[&m.id].setting_entities()),
                    )
                    .await?;
                    let mut records = DayRecords::load(tx, caller.org_id, from, date, &ids).await?;
                    let part_time = PartTime::load(tx, &ids, lead, date).await?;
                    let judged = date < today;
                    let closes = Closes::load(tx).await?;
                    let mut ledger = Ledger::default();
                    let mut marks = MarkCounts::default();
                    let mut issues = BTreeMap::<Mark, IssueGroup>::new();
                    let rank = u.org.tree_rank();
                    let at = |id: Option<Uuid>| id.and_then(|x| rank.get(&x).copied());
                    // The workplace's own group (no department) first, then its departments
                    // in the chart's order.
                    let mut groups: BTreeMap<
                        (usize, Option<usize>, String, Option<Uuid>),
                        BoardGroup,
                    > = BTreeMap::new();
                    for p in &people {
                        let mut week = person_days(
                            &u,
                            &whole[&p.id],
                            u.week_start(p, date),
                            date,
                            &mut records,
                            &settings,
                            today,
                            &part_time,
                            |d| rules.weekly(d),
                        )?;
                        let Some((_, _, e, mut entry)) = week.pop() else {
                            continue;
                        };
                        // The oldest issue of the month is still looked for in the days before.
                        for (d, _, _, entry) in week {
                            records
                                .entries
                                .extend(entry.map(|entry| ((p.id, d), entry)));
                        }
                        if let Some(entry) = &mut entry
                            && !access(BoardReadTarget::Person { workplace: None })?
                        {
                            entry.created_by_name.clear();
                        }
                        count(&mut marks, &e.marks, e.declared);
                        for mark in &e.marks {
                            issues
                                .entry(*mark)
                                .or_insert(IssueGroup {
                                    kind: *mark,
                                    count: 0,
                                    earliest_date: date,
                                })
                                .count += 1;
                        }
                        let row = BoardRow {
                            employee_id: p.id,
                            employee_number: p.number.clone(),
                            name: p.name.clone(),
                            own: own == Some(p.id),
                            day: day_read(date, e, entry),
                            month_state: closes.state(date, &[branch_of(&u, p)]),
                        };
                        let counted = classify(&mut ledger, judged, &row.day);
                        let name = group_name(&u.org, p);
                        let g = groups
                            .entry((
                                at(p.workplace_id).unwrap_or(usize::MAX),
                                at(p.unit),
                                name.clone(),
                                p.unit,
                            ))
                            .or_insert_with(|| BoardGroup {
                                workplace_id: p.workplace_id,
                                unit_id: p.unit,
                                name,
                                people: 0,
                                normal: 0,
                                no_schedule: 0,
                                rest: 0,
                                marks: MarkCounts::default(),
                                rows: Vec::new(),
                                hidden: 0,
                                clocked_in: 0,
                                waiting: 0,
                                on_leave: 0,
                            });
                        if counted == Counted::OnLeave {
                            g.on_leave += 1;
                            continue;
                        }
                        g.people += 1;
                        g.no_schedule += i64::from(row.day.plan.kind == DayKind::NoSchedule);
                        count(&mut g.marks, &row.day.marks, declared(&row.day));
                        let open = q.unit_id.is_some() && q.unit_id == p.unit;
                        if counted == Counted::DayOff {
                            g.rest += 1;
                        } else if counted == Counted::Subject && row.day.marks.is_empty() {
                            g.normal += 1;
                        }
                        let folded = row.day.marks.is_empty().then_some(match counted {
                            Counted::ClockedIn => Folded::ClockedIn,
                            Counted::Waiting => Folded::Waiting,
                            _ => Folded::Others,
                        });
                        let listed = match q.folded {
                            Some(part) => folded == Some(part),
                            None => folded.is_none() || (q.all_rows && !q.issues_only) || open,
                        };
                        if listed {
                            g.rows.push(row);
                        } else if let Some(part) = folded {
                            g.hidden += 1;
                            g.clocked_in += i64::from(part == Folded::ClockedIn);
                            g.waiting += i64::from(part == Folded::Waiting);
                        }
                    }
                    let mut groups: Vec<BoardGroup> = groups.into_values().collect();
                    let next_cursor = super::board_page::page(&mut groups, &q);
                    super::board_issues::earliest(
                        &u,
                        &settings,
                        &members,
                        &records,
                        today,
                        permitted,
                        &mut issues,
                    )?;
                    Ok(DayBoard {
                        date,
                        judged,
                        ledger,
                        marks,
                        issue_groups: issues.into_values().collect(),
                        next_cursor,
                        groups,
                    })
                })
            },
        )
        .await
    }
}
