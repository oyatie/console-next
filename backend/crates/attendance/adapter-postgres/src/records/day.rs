//! One person-day evaluated: plan from the work schedule, the current entry, the
//! recognition and the marks. Every read and the save preview share it.

use super::decisions::DayRecords;
use console_attendance_application::records_read::{
    DayRead, EntryRead, GridCell, GridTotals, MarkCounts, PlanRead, PlannedVsActualRead,
    RecognitionRead,
};
use console_attendance_domain::records::{
    EntryKind, IntervalCategory, Mark, OffWork, PlannedVsActual, RecognitionInterval, Thresholds,
    Tone, compute_planned_vs_actual, evaluate_with_decisions, marks,
};
use console_attendance_domain::schedule::DayPlan;
use sqlx::{Postgres, Transaction};
use std::collections::HashSet;
use time::Date;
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
}

/// Whether a day owes a schedule: a person on a leave of absence with nothing recorded owes none. Time recorded then
/// still needs a schedule to judge it, so it is held like any other unscheduled time.
pub(crate) fn owes_schedule(off_work: Option<OffWork>, entry: Option<&EntryRead>) -> bool {
    off_work != Some(OffWork::LeaveOfAbsence) || entry.is_some_and(|e| e.kind != EntryKind::Void)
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
    let empty = Default::default();
    let decisions = records.decisions.get(&(p.id, date)).unwrap_or(&empty);
    let (recorded, mut rec) = evaluate_with_decisions(
        &plan,
        kind,
        segments,
        &decisions.prior,
        &decisions.post,
        &decisions.not_work,
    );
    rec.over_cap = decisions.over_cap.iter().any(|w| {
        rec.intervals.iter().any(|i| {
            matches!(
                i.category,
                IntervalCategory::Overtime | IntervalCategory::Holiday
            ) && i.start < w.end
                && w.start < i.end
        })
    });
    // A shortfall is judged only after the KST work date has ended.
    if date >= today {
        rec.late_in = 0;
        rec.early_out = 0;
        rec.away = 0;
    }
    // A record is owed for a day that has ended, unless leave or a leave of absence took the person off work.
    let off_work = records.off_work.get(&(p.id, date)).copied();
    let owed = date < today && off_work.is_none();
    let mut marks = marks(
        plan.kind,
        plan.holiday_work,
        recorded,
        &rec,
        owed,
        thresholds,
    );
    if !owes_schedule(off_work, entry) {
        marks.retain(|m| *m != Mark::NoSchedule);
    }
    let intervals = std::mem::take(&mut rec.intervals);
    let planned_vs_actual = compute_planned_vs_actual(&plan, &rec, &intervals);
    Evaluated {
        plan,
        recognition: rec.into(),
        intervals,
        marks,
        planned_vs_actual,
        off_work,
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
    let pva = PlannedVsActualRead {
        scheduled_minutes: e.planned_vs_actual.scheduled_minutes,
        actual_worked_minutes: e.planned_vs_actual.actual_worked_minutes,
        overtime_minutes: e.planned_vs_actual.overtime_minutes,
        night_minutes: e.planned_vs_actual.night_minutes,
        holiday_minutes: e.planned_vs_actual.holiday_minutes,
        variance_minutes: e.planned_vs_actual.variance_minutes,
        source_provenance: source_provenance(entry.as_ref()),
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
    }
}

pub(crate) fn grid_cell(date: Date, e: &Evaluated, entry: Option<&EntryRead>) -> GridCell {
    let live = entry.filter(|x| x.kind != EntryKind::Void);
    let r = e.recognition;
    GridCell {
        date,
        plan_kind: e.plan.kind,
        entry_id: entry.map(|x| x.id),
        entry_kind: live.map(|x| x.kind),
        segments: live.map(|x| x.segments.clone()).unwrap_or_default(),
        source: live.map(|x| x.source.clone()),
        recognised: r.recognised,
        unrecognised: r.excess_open,
        not_worked: r.late_in + r.early_out + r.away,
        marks: e.marks.clone(),
        off_work: e.off_work,
    }
}

pub(crate) fn count(counts: &mut MarkCounts, marks: &[Mark]) {
    for m in marks {
        match m.tone() {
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
        match m.tone() {
            Tone::Blocking => t.blocking += 1,
            Tone::Decision => t.decision += 1,
            Tone::Info => {}
        }
    }
}
