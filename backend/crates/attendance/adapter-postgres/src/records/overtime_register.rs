// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{day::evaluate_day, decisions::DayRecords};
use crate::schedule::{
    ScheduleStoreError,
    org::{Person, load_org},
    universe::{Universe, today_kst},
};
use console_attendance_application::overtime::OvertimeSourceRow;
use console_attendance_domain::records::{IntervalCategory as C, IntervalReason as R, Thresholds};
use console_attendance_domain::schedule::Window;
use sqlx::{Postgres, Transaction};
use std::collections::BTreeSet;
use time::Date;
use uuid::Uuid;

pub(super) async fn sources(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    p: &Person,
    date: Date,
) -> Result<Vec<OvertimeSourceRow>, ScheduleStoreError> {
    let records = DayRecords::load(tx, org, date, date, &[p.id]).await?;
    let Some(entry) = records.entries.get(&(p.id, date)) else {
        return Ok(vec![]);
    };
    let scope = load_org(tx).await?;
    let u = Universe::load(tx, scope, (date.year(), date.year())).await?;
    Ok(rows(&u, &records, p, date, entry))
}

pub(super) fn rows(
    u: &Universe,
    records: &DayRecords,
    p: &Person,
    date: Date,
    entry: &console_attendance_application::records_read::EntryRead,
) -> Vec<OvertimeSourceRow> {
    let day = evaluate_day(
        u,
        p,
        date,
        Some(entry),
        records,
        today_kst(),
        Thresholds::default(),
    );
    let empty = Default::default();
    let evidence = records.decisions.get(&(p.id, date)).unwrap_or(&empty);
    let mut boundaries = BTreeSet::new();
    for &(_, _, w, _) in &evidence.approved_sources {
        boundaries.extend([w.start, w.end]);
    }
    for (_, _, w) in &evidence.not_work_sources {
        boundaries.extend([w.start, w.end]);
    }
    for (_, w, _) in &evidence.rejected {
        boundaries.extend([w.start, w.end]);
    }
    for (s, e) in Window::NIGHT_PERIODS {
        boundaries.extend([s, e]);
    }
    let mut rows = Vec::new();
    for interval in day.intervals {
        if matches!(interval.category, C::Break | C::Work) {
            continue;
        }
        let mut start = interval.start;
        for &end in boundaries
            .range((
                std::ops::Bound::Excluded(start),
                std::ops::Bound::Excluded(interval.end),
            ))
            .chain(std::iter::once(&interval.end))
        {
            let rejection = evidence
                .rejected
                .iter()
                .filter(|(_, w, _)| w.start <= start && end <= w.end)
                .min_by_key(|(id, _, _)| *id);
            let source = evidence
                .approved_sources
                .iter()
                .filter(|(_, _, w, prior)| {
                    w.start <= start
                        && end <= w.end
                        && *prior == (interval.reason_code == R::PriorApprovedOvertime)
                })
                .min_by_key(|(_, id, _, _)| *id)
                .filter(|_| {
                    matches!(
                        interval.reason_code,
                        R::PriorApprovedOvertime | R::PostApprovedOvertime
                    )
                });
            let exclusion = evidence
                .not_work_sources
                .iter()
                .filter(|(_, _, w)| {
                    interval.category == C::NotWork && w.start <= start && end <= w.end
                })
                .min_by_key(|(_, id, _)| *id);
            let state = if !interval.recognised {
                "EXCLUDED"
            } else if source.is_some() {
                "APPROVED"
            } else if rejection.is_some() {
                "DISPUTED"
            } else if interval.category == C::Disputed {
                "SCHEDULE_REQUIRED"
            } else {
                "OPEN"
            };
            let mut components: Vec<_> =
                super::overtime_source::pay_component(interval.category, day.plan.kind)
                    .into_iter()
                    .collect();
            if !components.is_empty()
                && Window::NIGHT_PERIODS
                    .iter()
                    .any(|&(s, e)| s <= start && end <= e)
            {
                components.push("NIGHT");
            }
            rows.push(OvertimeSourceRow {
                employee_id: p.id,
                work_date: date,
                entry_id: entry.id,
                from_minutes: start,
                to_minutes: end,
                attendance_category: interval.category,
                reason_code: interval.reason_code,
                recognised: interval.recognised,
                settlement_state: state,
                pay_components: components,
                evidence_kind: source.map(|s| s.0).or(exclusion.map(|r| r.0)),
                evidence_id: source.map(|s| s.1).or(exclusion.map(|r| r.1)),
                prior_rejection_id: rejection.map(|r| r.0),
                prior_rejection_reason: rejection.and_then(|r| r.2.clone()),
            });
            start = end;
        }
    }
    rows
}
