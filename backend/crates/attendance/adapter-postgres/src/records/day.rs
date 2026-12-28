//! One person-day evaluated: plan from the work schedule, the current entry, the
//! recognition and the marks. Every read and the save preview share it.

use super::clocks::kst;
use super::decisions::{DayDecisions, DayRecords};
use console_attendance_application::records_read::{
    DayRead, EntryRead, GridCell, GridTotals, MarkCounts, PlanRead, PlannedVsActualRead,
    RecognitionRead,
};
use console_attendance_domain::close::MonthState;
use console_attendance_domain::records::{
    BUCKET_KEYS, EntryKind, HalfLeave, IntervalCategory, Mark, OffWork, OpenClockIn,
    PlannedVsActual, RecognitionInterval, Thresholds, Tone, compute_planned_vs_actual,
    declared_planned_vs_actual, evaluate_declared, evaluate_with_decisions, marks, open_clock_in,
    with_break,
};
use console_attendance_domain::schedule::{DayKind, DayPlan, Window};
use sqlx::{Postgres, Transaction};
use std::collections::HashSet;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::schedule::ScheduleStoreError;
use crate::schedule::org::Person;
use crate::schedule::read::shift_read;
use crate::schedule::universe::Universe;

pub(crate) struct Evaluated {
    pub plan: DayPlan,
    pub recognition: RecognitionRead,
    pub intervals: Vec<RecognitionInterval>,
    pub marks: Vec<Mark>,
    pub planned_vs_actual: PlannedVsActual,
    pub off_work: Option<OffWork>,
    pub half_leave: Vec<HalfLeave>,
    /// The minutes missing late, early and between with no leave taken out of them: what a month
    /// close stores and payroll reads.
    pub missing: [u32; 3],
    /// Recorded as hours without clock times.
    pub declared: bool,
    /// Nothing is recorded, and no mark says what the day is without: the company had not begun.
    pub not_yet: bool,
}

/// Whether a day owes a schedule: a person on a leave of absence with nothing recorded owes none. Time recorded then
/// still needs a schedule to judge it, so it is held like any other unscheduled time.
pub(crate) fn owes_schedule(off_work: Option<OffWork>, entry: Option<&EntryRead>) -> bool {
    off_work != Some(OffWork::LeaveOfAbsence) || entry.is_some_and(|e| e.kind != EntryKind::Void)
}

/// Whether a recorded day's minutes are known: typed hours classify themselves; clock times need
/// a schedule and a clock-out.
pub(crate) fn counted(day: &Evaluated, entry: &EntryRead) -> bool {
    (day.plan.kind != DayKind::NoSchedule || day.declared) && entry.kind != EntryKind::ClockInOnly
}

/// Where a clock-in with no clock-out stands at the minute `now` of its date: judged by the plan of
/// the day and the overtime approved after it. The person, the week and the boards all ask here.
pub(super) fn stands(
    plan: Option<&DayPlan>,
    decisions: Option<&DayDecisions>,
    clock_in: u16,
    thresholds: Thresholds,
    now: i64,
) -> OpenClockIn {
    let planned = plan.and_then(|p| p.shift.as_ref()).map(|s| s.end);
    let approved = decisions.into_iter().flat_map(|d| &d.prior).map(|w| w.end);
    let end = planned.into_iter().chain(approved).max();
    open_clock_in(clock_in, end, thresholds.long_span_minutes, now)
}

/// The people of `people` who owe no schedule on `date`, by [`owes_schedule`].
pub(crate) async fn owing_no_schedule(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    date: Date,
    people: &[Uuid],
) -> Result<HashSet<Uuid>, ScheduleStoreError> {
    let away = super::off_work::off_work(tx, org, date, date, people).await?;
    if away.is_empty() {
        return Ok(HashSet::new());
    }
    let entries = super::entries::current(tx, date, date, Some(people)).await?;
    Ok(away
        .into_iter()
        .filter(|(day, why)| !owes_schedule(Some(*why), entries.get(day)))
        .map(|((person, _), _)| person)
        .collect())
}

pub(crate) fn evaluate_day(
    u: &Universe,
    p: &Person,
    date: Date,
    entry: Option<&EntryRead>,
    records: &DayRecords,
    today: Date,
    thresholds: Thresholds,
) -> Evaluated {
    let refs = u.layers_for(p);
    let (_, plan) = u.day(p, &refs, date);
    let (kind, segments) = match entry {
        Some(e) if e.kind != EntryKind::Void => (Some(e.kind), e.segments.as_slice()),
        _ => (None, &[][..]),
    };
    let filled = filled_break(&plan, entry);
    let carved = filled.map(|b| with_break(segments, b));
    let segments = carved.as_deref().unwrap_or(segments);
    let empty = Default::default();
    let decisions = records.decisions.get(&(p.id, date)).unwrap_or(&empty);
    let declared = entry
        .filter(|e| e.kind == EntryKind::Declared)
        .and_then(|e| e.declared);
    // Approvals in minutes stay with the entry they approved: a draft replacing it has none.
    let post_minutes = decisions
        .post_minutes
        .filter(|(id, _)| entry.is_some_and(|e| e.id == *id))
        .map_or(0, |(_, m)| m);
    let (recorded, mut rec) = match declared {
        // Hours have no clock times to place a window on: approvals count in minutes.
        Some(d) => {
            let minutes =
                |ws: &[Window]| ws.iter().map(|w| u32::from(w.end - w.start)).sum::<u32>();
            evaluate_declared(
                &plan,
                d,
                minutes(&decisions.prior),
                minutes(&decisions.post) + post_minutes,
            )
        }
        None => evaluate_with_decisions(
            &plan,
            kind,
            segments,
            (&decisions.prior, &decisions.post, &decisions.not_work),
        ),
    };
    rec.over_cap = if declared.is_some() {
        !decisions.over_cap.is_empty() && rec.approved > 0
    } else {
        decisions.over_cap.iter().any(|w| {
            rec.intervals.iter().any(|i| {
                matches!(
                    i.category,
                    IntervalCategory::Overtime | IntervalCategory::Holiday
                ) && i.start < w.end
                    && w.start < i.end
            })
        })
    };
    // A shortfall is judged only after the KST work date has ended.
    if date >= today {
        rec.late_in = 0;
        rec.early_out = 0;
        rec.away = 0;
    }
    let missing = [rec.late_in, rec.early_out, rec.away];
    let half_leave = records.half_leave.get(&(p.id, date));
    let half_leave = half_leave.cloned().unwrap_or_default();
    let shift = plan.shift.as_ref().filter(|_| plan.kind == DayKind::Work);
    // Typed hours carry only the lateness their author meant.
    if declared.is_none() {
        let scheduled = shift.map_or(0, |s| u32::from(s.minutes()));
        super::half_leave::excuse(&half_leave, scheduled, &mut rec);
    }
    // A record is owed for a day that has ended, unless leave or a leave of absence took the person off work.
    let off_work = records.off_work.get(&(p.id, date)).copied();
    let over = match (kind, segments.first()) {
        (Some(EntryKind::ClockInOnly), Some(at)) => {
            let (day, minute) = kst(OffsetDateTime::now_utc());
            let now = (day - date).whole_minutes() + minute;
            stands(Some(&plan), Some(decisions), at.start, thresholds, now) != OpenClockIn::AtWork
        }
        _ => date < today && off_work.is_none(),
    };
    let mut marks = marks(
        plan.kind,
        plan.holiday_work,
        recorded,
        &rec,
        over,
        thresholds,
    );
    if !owes_schedule(off_work, entry) {
        marks.retain(|m| *m != Mark::NoSchedule);
    }
    // What was recorded is judged on any day, and a day the person pressed their clock on is owed on any.
    let not_yet = kind.is_none()
        && !marks.is_empty()
        && !records.pressed.contains(&(p.id, date))
        && u.beginnings.not_yet(date, plan.kind);
    if not_yet {
        marks.clear();
    }
    let intervals = std::mem::take(&mut rec.intervals);
    let planned_vs_actual = match declared {
        Some(d) => declared_planned_vs_actual(&plan, d),
        None => compute_planned_vs_actual(&plan, &rec, &intervals),
    };
    Evaluated {
        plan,
        recognition: rec.into(),
        intervals,
        marks,
        planned_vs_actual,
        off_work,
        half_leave,
        missing,
        declared: declared.is_some(),
        not_yet,
    }
}

/// The break a save filled in, while the day still has no schedule: once one is assigned
/// to the day, its breaks apply and the filled break is dropped.
fn filled_break(plan: &DayPlan, entry: Option<&EntryRead>) -> Option<u16> {
    entry.and_then(|e| shown_break(plan.kind, e))
}

fn shown_break(kind: DayKind, entry: &EntryRead) -> Option<u16> {
    entry.break_minutes.filter(|_| kind == DayKind::NoSchedule)
}

/// An entry as every read shows it on a day of `kind`: the filled break only while the day
/// has no schedule.
pub(crate) fn as_shown(kind: DayKind, entry: EntryRead) -> EntryRead {
    EntryRead {
        break_minutes: shown_break(kind, &entry),
        ..entry
    }
}

pub(crate) fn plan_read(plan: &DayPlan) -> PlanRead {
    PlanRead {
        kind: plan.kind,
        shift: plan.shift.as_ref().map(shift_read),
        holiday_name: plan.holiday_name.clone(),
        holiday_work: plan.holiday_work,
    }
}

fn source_provenance(entry: Option<&EntryRead>) -> String {
    match entry {
        None => "NONE".to_owned(),
        Some(e) if e.kind == EntryKind::Void => "NONE".to_owned(),
        Some(e) => format!("{}:{}", e.source, e.evidence_kind),
    }
}

pub(crate) fn day_read(date: Date, e: Evaluated, entry: Option<EntryRead>) -> DayRead {
    let entry = entry.map(|x| as_shown(e.plan.kind, x));
    let pva = PlannedVsActualRead {
        scheduled_minutes: e.planned_vs_actual.scheduled_minutes,
        actual_worked_minutes: e.planned_vs_actual.actual_worked_minutes,
        overtime_minutes: e.planned_vs_actual.overtime_minutes,
        night_minutes: e.planned_vs_actual.night_minutes,
        holiday_minutes: e.planned_vs_actual.holiday_minutes,
        variance_minutes: e.planned_vs_actual.variance_minutes,
        source_provenance: source_provenance(entry.as_ref()),
        buckets: BUCKET_KEYS
            .into_iter()
            .zip(e.planned_vs_actual.buckets)
            .collect(),
    };
    DayRead {
        date,
        plan: plan_read(&e.plan),
        entry,
        recognition: e.recognition,
        intervals: e.intervals,
        marks: e.marks,
        planned_vs_actual: Some(pva),
        off_work: e.off_work,
        half_leave: e.half_leave,
        clock: None,
        month_state: None,
        week_elsewhere_minutes: None,
    }
}

pub(crate) fn grid_cell(
    date: Date,
    e: &Evaluated,
    entry: Option<&EntryRead>,
    month_state: Option<MonthState>,
) -> GridCell {
    let live = entry.filter(|x| x.kind != EntryKind::Void);
    let r = e.recognition;
    let shift = e.plan.shift.as_ref();
    GridCell {
        date,
        plan_kind: e.plan.kind,
        shift: shift.map(|s| Window {
            start: s.start,
            end: s.end,
        }),
        slot_code: shift.and(e.plan.slot_code.clone()),
        entry_id: entry.map(|x| x.id),
        entry_kind: live.map(|x| x.kind),
        segments: live.map(|x| x.segments.clone()).unwrap_or_default(),
        declared: live.and_then(|x| x.declared),
        break_minutes: filled_break(&e.plan, live),
        source: live.map(|x| x.source.clone()),
        recognised: r.recognised,
        unrecognised: r.excess_open,
        not_worked: r.late_in + r.early_out + r.away,
        marks: e.marks.clone(),
        off_work: e.off_work,
        half_leave: e.half_leave.clone(),
        month_state,
    }
}

/// `declared`: the day is recorded as hours, where a missing schedule only informs.
pub(crate) fn count(counts: &mut MarkCounts, marks: &[Mark], declared: bool) {
    for m in marks {
        match m.tone_on(declared) {
            Tone::Blocking => counts.blocking += 1,
            Tone::Decision => counts.decision += 1,
            Tone::Info => counts.info += 1,
        }
    }
}

pub(crate) fn add(t: &mut GridTotals, e: &Evaluated) {
    let r = e.recognition;
    let pva = e.planned_vs_actual;
    t.recognised += r.recognised;
    t.approved += r.approved;
    t.outside_scheduled += r.outside_scheduled;
    t.unrecognised += r.excess_open;
    t.not_worked += r.late_in + r.early_out + r.away;
    t.planned_minutes += pva.scheduled_minutes;
    t.overtime_minutes += pva.overtime_minutes;
    t.night_minutes += pva.night_minutes;
    t.holiday_minutes += pva.holiday_minutes;
    t.variance_minutes = t.variance_minutes.saturating_add(pva.variance_minutes);
    for m in &e.marks {
        match m.tone_on(e.declared) {
            Tone::Blocking => t.blocking += 1,
            Tone::Decision => t.decision += 1,
            Tone::Info => {}
        }
    }
}
