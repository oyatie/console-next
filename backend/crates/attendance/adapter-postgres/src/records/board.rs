//! Daily · Simple (A1-day): the partition ledger, then workplace › department groups with
//! issue rows first and clean rows folded. Groups follow the chart's order
//! (workplace, then its departments in their stored order), never the name.

use std::{collections::BTreeMap, future::Future, pin::Pin};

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

use super::day::{count, day_read, evaluate_day, owes_schedule};
use super::decisions::DayRecords;
use super::roster::{load_members, own_employee};
use super::thresholds::RecordSettings;
use crate::PgAttendanceStore;
use crate::schedule::org::{OrgModel, Person, load_org};
use crate::schedule::preview::branch_of;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{Closes, ScheduleStoreError};

#[derive(Debug, Clone, Default)]
pub struct BoardQuery {
    pub date: Option<Date>,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    pub issues_only: bool,
    pub no_schedule_only: bool,
    pub all_rows: bool,
    pub mark: Option<Mark>,
    pub cursor: Option<Uuid>,
    pub limit: Option<usize>,
}

/// Authorization port: the REST face loads Cedar facts inside this read transaction.
pub enum BoardReadTarget {
    Scope(Level, Uuid),
    Person { workplace: Option<Uuid> },
}
pub type BoardReadAccess =
    Box<dyn Fn(BoardReadTarget) -> Result<bool, ScheduleStoreError> + Send + Sync>;
pub type BoardAccessFuture<'a> =
    Pin<Box<dyn Future<Output = Result<BoardReadAccess, ScheduleStoreError>> + Send + 'a>>;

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
                .filter_map(|(id, _)| org.units.get(id).map(|x| x.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    path.insert(0, site);
    path.join(" › ")
}

/// The day's live entry is hours without clock times.
fn declared(day: &DayRead) -> bool {
    day.entry
        .as_ref()
        .is_some_and(|e| e.kind == EntryKind::Declared)
}

/// Where `classify` put a person-day, for the group lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counted {
    /// On a leave of absence with nothing recorded: not an attendance subject that day, counted in `on_leave` alone.
    OnLeave,
    /// A day off, counted in `rest`.
    DayOff,
    /// In any other part.
    Subject,
}

/// Puts the person-day in its part of the ledger.
fn classify(l: &mut Ledger, judged: bool, d: &DayRead) -> Counted {
    let work = d.plan.kind == DayKind::Work || d.plan.holiday_work;
    let kind = d
        .entry
        .as_ref()
        .map(|e| e.kind)
        .filter(|k| *k != EntryKind::Void);
    let slot = match (d.plan.kind, kind) {
        // A person on a leave of absence with nothing recorded owes neither a record nor a schedule, by the same rule
        // the marks, the close and the schedule tree follow.
        _ if !owes_schedule(d.off_work, d.entry.as_ref()) => {
            l.on_leave += 1;
            return Counted::OnLeave;
        }
        (DayKind::NoSchedule, _) => &mut l.no_schedule,
        // A day of annual leave owes nothing, so it is counted with the days off.
        (_, None) if !work || d.off_work.is_some() => {
            l.rest += 1;
            l.people += 1;
            return Counted::DayOff;
        }
        (_, None) if !judged => &mut l.pending,
        (_, None) => &mut l.no_record,
        (_, Some(EntryKind::ClockInOnly)) => &mut l.missing_out,
        (_, Some(EntryKind::Absent)) => &mut l.absent,
        (_, Some(EntryKind::OutsideWork)) => &mut l.outside,
        (_, Some(EntryKind::BusinessTrip)) => &mut l.trip,
        _ if d.recognition.late_in + d.recognition.early_out + d.recognition.away > 0 => {
            &mut l.late_or_early
        }
        _ => &mut l.normal,
    };
    *slot += 1;
    l.people += 1;
    Counted::Subject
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
                    let u = Universe::load(tx, org, (date.year(), date.year())).await?;
                    let access = load_access(tx).await?;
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
                    let members = load_members(tx, first, date, None).await?;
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
                        access(BoardReadTarget::Person {
                            workplace: p.workplace_id,
                        })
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
                        members.iter().flat_map(|m| m.setting_entities()),
                    )
                    .await?;
                    let mut records =
                        DayRecords::load(tx, caller.org_id, first, date, &ids).await?;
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
                        let entry = records.entries.remove(&(p.id, date));
                        let e = evaluate_day(
                            &u,
                            p,
                            date,
                            entry.as_ref(),
                            &records,
                            today,
                            settings.for_entity(p.legal_entity_id)?,
                        );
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
                        } else if row.day.marks.is_empty() {
                            g.normal += 1;
                        }
                        if (q.all_rows && !q.issues_only) || open || !row.day.marks.is_empty() {
                            g.rows.push(row);
                        } else {
                            g.hidden += 1;
                        }
                    }
                    let mut groups: Vec<BoardGroup> = groups.into_values().collect();
                    if q.issues_only {
                        groups.retain(|g| g.marks.blocking + g.marks.decision + g.marks.info > 0);
                    }
                    for g in &mut groups {
                        if q.no_schedule_only {
                            g.rows.retain(|r| r.day.plan.kind == DayKind::NoSchedule);
                            g.hidden = 0;
                        }
                        g.rows.sort_by_key(|r| {
                            (
                                r.day.marks.is_empty(),
                                r.day
                                    .marks
                                    .iter()
                                    .map(|m| m.tone_on(declared(&r.day)))
                                    .min(),
                                r.employee_number.clone(),
                            )
                        });
                    }
                    if q.no_schedule_only {
                        groups.retain(|g| g.no_schedule > 0);
                    }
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

#[cfg(test)]
mod tests {
    use console_attendance_application::records_read::{EntryRead, PlanRead, RecognitionRead};
    use console_attendance_domain::records::OffWork;
    use time::OffsetDateTime;
    use time::macros::date;

    use super::*;

    fn day(entry: Option<EntryKind>, off_work: Option<OffWork>) -> DayRead {
        DayRead {
            date: date!(2026 - 10 - 13),
            plan: PlanRead {
                kind: DayKind::Work,
                shift: None,
                holiday_name: None,
                holiday_work: false,
            },
            entry: entry.map(|kind| EntryRead {
                id: Uuid::nil(),
                batch_id: Uuid::nil(),
                kind,
                segments: Vec::new(),
                declared: None,
                break_minutes: None,
                source: "MANUAL".into(),
                evidence_kind: "PAPER_SHEET".into(),
                reason: None,
                supersedes_id: None,
                undone: false,
                created_at: OffsetDateTime::UNIX_EPOCH,
                created_by_name: String::new(),
            }),
            recognition: RecognitionRead::default(),
            intervals: Vec::new(),
            marks: Vec::new(),
            planned_vs_actual: None,
            off_work,
        }
    }

    fn ledger(judged: bool, d: &DayRead) -> (Ledger, Counted) {
        let mut l = Ledger::default();
        let counted = classify(&mut l, judged, d);
        (l, counted)
    }

    #[test]
    fn a_day_of_annual_leave_counts_as_a_day_off_on_the_ledger() {
        // Nothing is pending on a day nobody owes a record for, even before it ends.
        for judged in [true, false] {
            let (l, counted) = ledger(judged, &day(None, Some(OffWork::AnnualLeave)));
            assert_eq!(counted, Counted::DayOff);
            assert_eq!(
                (l.rest, l.no_record, l.pending, l.people, l.on_leave),
                (1, 0, 0, 1, 0),
                "judged={judged}"
            );
        }
        let (l, counted) = ledger(true, &day(None, None));
        assert_eq!(
            (l.rest, l.no_record, counted),
            (0, 1, Counted::Subject),
            "an unrecorded work day stays a gap"
        );
    }

    #[test]
    fn a_person_on_a_leave_of_absence_is_left_out_of_the_head_count() {
        for judged in [true, false] {
            let (l, counted) = ledger(judged, &day(None, Some(OffWork::LeaveOfAbsence)));
            assert_eq!(counted, Counted::OnLeave);
            assert_eq!(
                (l.people, l.rest, l.no_record, l.pending, l.on_leave),
                (0, 0, 0, 0, 1),
                "judged={judged}"
            );
        }
        // A person on a leave of absence owes no schedule either.
        let mut unscheduled = day(None, Some(OffWork::LeaveOfAbsence));
        unscheduled.plan.kind = DayKind::NoSchedule;
        let (l, counted) = ledger(true, &unscheduled);
        assert_eq!(counted, Counted::OnLeave);
        assert_eq!((l.people, l.no_schedule, l.on_leave), (0, 0, 1));
    }

    #[test]
    fn a_record_made_on_a_day_of_leave_is_counted_as_recorded() {
        for why in [OffWork::AnnualLeave, OffWork::LeaveOfAbsence] {
            let (l, counted) = ledger(true, &day(Some(EntryKind::Times), Some(why)));
            assert_eq!(counted, Counted::Subject);
            assert_eq!((l.normal, l.rest, l.on_leave), (1, 0, 0), "{why:?}");
        }
    }

    #[test]
    fn time_recorded_during_a_leave_of_absence_without_a_schedule_is_short_of_one() {
        // Its time is held until a schedule judges it, so it is not normal.
        let mut unscheduled = day(Some(EntryKind::Times), Some(OffWork::LeaveOfAbsence));
        unscheduled.plan.kind = DayKind::NoSchedule;
        let (l, counted) = ledger(true, &unscheduled);
        assert_eq!(
            (l.normal, l.no_schedule, l.people, counted),
            (0, 1, 1, Counted::Subject)
        );
    }

    #[test]
    fn only_a_leave_of_absence_with_nothing_but_a_void_recorded_owes_no_schedule() {
        let away = Some(OffWork::LeaveOfAbsence);
        for entry in [None, Some(EntryKind::Void)] {
            let d = day(entry, away);
            assert!(!owes_schedule(d.off_work, d.entry.as_ref()), "{entry:?}");
        }
        // Anything else recorded then needs a schedule to judge it.
        for kind in [
            EntryKind::Times,
            EntryKind::Absent,
            EntryKind::ClockInOnly,
            EntryKind::OutsideWork,
            EntryKind::BusinessTrip,
        ] {
            let d = day(Some(kind), away);
            assert!(owes_schedule(d.off_work, d.entry.as_ref()), "{kind:?}");
        }
        for off_work in [None, Some(OffWork::AnnualLeave)] {
            assert!(owes_schedule(off_work, None), "{off_work:?}");
        }
    }
}
