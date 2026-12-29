//! Typed cells judged against the roster, the work schedule, the current entry
//! (If-Match), closed months and the caller's own row. Preview, save, correction
//! and record void all decide here, so they answer alike.

use std::collections::{HashMap, HashSet};

use console_attendance_application::CallerScope;
use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::{
    AdjustmentKind, CellPreview, Conflict, EntryRead, MarkCounts, SaveAdjustment,
};
use console_attendance_domain::records::{
    CellRefusal, Declared, EntryKind, ParseRefusal, classify, resolve_hours, resolve_value,
};
use console_attendance_domain::schedule::Window;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::break_prefill::floor_break;
use super::day::{as_shown, count, day_read, evaluate_day};
use super::decisions::DayRecords;
use super::own_record::records_alone;
use super::preview_week::show_weekly;
use super::roster::{load_members, own_employee};
use super::thresholds::RecordSettings;
use super::weekly_limit::lead;
use super::write_reach::WriteReach;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::universe::{Universe, today_kst};
use crate::schedule::{Closes, ScheduleStoreError, codes, lock_months};

/// What a judged cell writes.
pub(crate) struct Write {
    pub kind: EntryKind,
    pub segments: Vec<Window>,
    pub declared: Option<Declared>,
    pub break_minutes: Option<u16>,
}

pub(crate) enum Outcome {
    Write(Write),
    Unchanged,
    Refused(&'static str),
    Conflict(Option<EntryRead>),
}

pub(crate) struct Judged {
    pub cell: CellInput,
    pub outcome: Outcome,
    pub preview: CellPreview,
    pub before: MarkCounts,
    pub after: MarkCounts,
    /// What the server changed in a written day, if anything.
    pub adjusted: Vec<SaveAdjustment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Judging {
    Preview,
    Save,
    /// Record void: the value is ignored and the day goes empty.
    Void,
}

pub(crate) async fn judge(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    cells: Vec<CellInput>,
    mode: Judging,
    hours: bool,
) -> Result<Vec<Judged>, ScheduleStoreError> {
    let reach = WriteReach::load(tx, caller).await?;
    let void = mode == Judging::Void;
    let today = today_kst();
    let (Some(first), Some(last)) = (
        cells.iter().map(|c| c.work_date).min(),
        cells.iter().map(|c| c.work_date).max(),
    ) else {
        return Ok(Vec::new());
    };
    let org = load_org(tx).await?;
    // A preview shows the days under the weekly limit, which counts the days before them.
    let from = if mode == Judging::Preview {
        lead(first)
    } else {
        first
    };
    let u = Universe::load(tx, org, (from.year(), last.year())).await?;
    let mut own = own_employee(tx, caller.user_id).await?;
    let ids: Vec<Uuid> = cells
        .iter()
        .map(|c| c.employee_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let members: HashMap<Uuid, _> = load_members(tx, from, last, Some(&ids))
        .await?
        .into_iter()
        .map(|m| (m.id, m))
        .collect();
    if let Some(member) = own.and_then(|id| members.get(&id)) {
        let days = cells.iter().filter(|c| c.employee_id == member.id);
        if records_alone(tx, caller, member, days.map(|c| c.work_date)).await? {
            own = None;
        }
    }
    let records = DayRecords::load(tx, caller.org_id, from, last, &ids).await?;
    // A person-day sent twice has no one value to save: every cell for it is refused.
    let twice = super::save_rules::sent_twice(&cells);
    let settings = RecordSettings::load(
        tx,
        caller.org_id,
        members.values().flat_map(|m| m.setting_entities()),
    )
    .await?;
    let mut closes = if mode == Judging::Preview {
        Closes::load(tx).await?
    } else {
        lock_months(tx, caller.org_id, cells.iter().map(|c| c.work_date)).await?;
        Closes::load(tx).await?.metered()
    };
    let mut out = Vec::with_capacity(cells.len());
    for cell in cells {
        let (id, date) = (cell.employee_id, cell.work_date);
        let now = records.entries.get(&(id, date));
        let refused = |code| (Outcome::Refused(code), None);
        // Somebody out of range is answered as somebody not there: the square alone is refused.
        let person = members.get(&id).and_then(|m| m.on(date));
        let person = person.filter(|p| reach.covers(&u, p));
        let mut long_span_minutes = None;
        let mut adjusted = Vec::new();
        let (outcome, after) = match &person {
            None => refused(codes::NOT_ON_ROSTER),
            Some(_) if own == Some(id) => refused(codes::OWN_ROW),
            Some(_) if twice.contains(&(id, date)) => refused(codes::DAY_TWICE),
            Some(p) if !closes.open_for(date, branch_of(&u, p)) => {
                refused(codes::ENTRY_MONTH_CLOSED)
            }
            Some(p) if now.map(|e| e.id) != cell.base_entry_id => {
                let (_, plan) = u.day(p, &u.layers_for(p), date);
                let mut current = now.cloned().map(|e| as_shown(plan.kind, e));
                // As on every read: who typed it may work elsewhere.
                if let Some(entry) = current.as_mut().filter(|_| !caller.org_wide) {
                    entry.created_by_name.clear();
                }
                (Outcome::Conflict(current), None)
            }
            Some(p) => {
                let threshold = settings.for_entity(p.legal_entity_id)?.long_span_minutes;
                long_span_minutes = Some(threshold);
                let (_, plan) = u.day(p, &u.layers_for(p), date);
                let resolved = if void {
                    Ok((EntryKind::Void, Vec::new(), None))
                } else if let Some(d) = cell.hours {
                    if hours {
                        resolve_hours(&plan, date > today, d)
                    } else {
                        Err(CellRefusal::Parse(ParseRefusal::HoursWithoutTimes))
                    }
                } else {
                    resolve_value(
                        &cell.value,
                        &plan,
                        date > today,
                        threshold,
                        cell.long_span_confirmed,
                        hours,
                    )
                };
                let resolved = resolved.map(|(kind, segments, declared)| {
                    let (segments, break_minutes) = if hours {
                        floor_break(&plan, kind, segments, &u, date)
                    } else {
                        (segments, None)
                    };
                    (kind, segments, declared, break_minutes)
                });
                match resolved {
                    Err(r) => refused(r.code()),
                    Ok((kind, segments, declared, break_minutes))
                        if now.is_some_and(|e| {
                            e.kind == kind
                                && e.segments == segments
                                && e.declared == declared
                                && e.break_minutes == break_minutes
                        }) =>
                    {
                        (Outcome::Unchanged, None)
                    }
                    Ok((kind, segments, declared, break_minutes)) => {
                        let c = declared.map(|d| classify(&plan, d));
                        adjusted = [
                            (AdjustmentKind::Split, c.map_or(0, |c| c.split)),
                            (
                                AdjustmentKind::BreakAdded,
                                u32::from(break_minutes.unwrap_or(0)),
                            ),
                            (
                                AdjustmentKind::RestDayNotHoliday,
                                c.map_or(0, |c| c.not_holiday),
                            ),
                        ]
                        .into_iter()
                        .filter(|(_, minutes)| *minutes > 0)
                        .map(|(kind, minutes)| SaveAdjustment {
                            employee_id: id,
                            work_date: date,
                            kind,
                            minutes,
                        })
                        .collect();
                        let draft = EntryRead {
                            id: Uuid::nil(),
                            batch_id: Uuid::nil(),
                            kind,
                            segments: segments.clone(),
                            declared,
                            break_minutes,
                            source: String::new(),
                            evidence_kind: String::new(),
                            reason: None,
                            supersedes_id: None,
                            undone: false,
                            created_at: time::OffsetDateTime::UNIX_EPOCH,
                            created_by_name: String::new(),
                        };
                        let e = evaluate_day(
                            &u,
                            p,
                            date,
                            Some(&draft),
                            &records,
                            today,
                            settings.for_entity(p.legal_entity_id)?,
                        );
                        let write = Write {
                            kind,
                            segments,
                            declared,
                            break_minutes,
                        };
                        (Outcome::Write(write), Some((e, draft)))
                    }
                }
            }
        };
        let mut before = MarkCounts::default();
        let mut after_counts = MarkCounts::default();
        if let Some(p) = &person {
            count(
                &mut before,
                &evaluate_day(
                    &u,
                    p,
                    date,
                    now,
                    &records,
                    today,
                    settings.for_entity(p.legal_entity_id)?,
                )
                .marks,
                now.is_some_and(|e| e.kind == EntryKind::Declared),
            );
        }
        let (status, code) = match &outcome {
            Outcome::Write(..) => ("OK", None),
            Outcome::Unchanged => ("UNCHANGED", None),
            Outcome::Refused(c) => ("REFUSED", Some(*c)),
            Outcome::Conflict(_) => ("CONFLICT", Some(codes::ENTRY_CONFLICT)),
        };
        let after = after.map(|(e, draft)| {
            count(&mut after_counts, &e.marks, e.declared);
            day_read(date, e, Some(draft))
        });
        if !matches!(outcome, Outcome::Write(..)) {
            after_counts = before;
        }
        out.push(Judged {
            preview: CellPreview {
                employee_id: id,
                work_date: date,
                long_span_minutes,
                status,
                code,
                after,
                approves_minutes: 0,
            },
            cell,
            outcome,
            before,
            after: after_counts,
            adjusted,
        });
    }
    if mode == Judging::Preview {
        show_weekly(tx, &u, &members, records, &settings, &mut out).await?;
    }
    closes.report();
    Ok(out)
}

/// The refusal a save answers when any cell cannot be written as asked.
pub(crate) fn refusal_of(judged: &[Judged]) -> Option<ScheduleStoreError> {
    let conflicts: Vec<Conflict> = judged
        .iter()
        .filter_map(|j| match &j.outcome {
            Outcome::Conflict(current) => Some(Conflict {
                employee_id: j.cell.employee_id,
                work_date: j.cell.work_date,
                base_entry_id: j.cell.base_entry_id,
                current: current.clone(),
                mine: j.cell.value.clone(),
            }),
            _ => None,
        })
        .collect();
    if !conflicts.is_empty() {
        return Some(ScheduleStoreError::EntryConflict(conflicts));
    }
    let refused: Vec<CellPreview> = judged
        .iter()
        .filter(|j| matches!(j.outcome, Outcome::Refused(_)))
        .map(|j| j.preview.clone())
        .collect();
    (!refused.is_empty()).then_some(ScheduleStoreError::CellsRefused(refused))
}
