// SPDX-License-Identifier: LicenseRef-Proprietary
//! What was decided about the signed-in person's own days: their overtime and their corrections.

use std::collections::HashMap;

use console_attendance_application::overtime::written;
use console_attendance_application::own_month::{
    OwnCorrection, OwnOvertime, OwnOvertimeStatus as Status,
};
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{EntryKind, IntervalReason};
use console_attendance_domain::schedule::{DayKind, Window};
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::day::{Evaluated, as_shown};
use super::decisions::DayDecisions;
use super::overtime_minutes::minutes_approvals;
use super::own_days::own_entry;
use crate::schedule::ScheduleStoreError;

fn row(date: Date, status: Status, window: Option<Window>, minutes: u32) -> OwnOvertime {
    OwnOvertime {
        date,
        status,
        from_minutes: window.map(|w| w.start),
        to_minutes: window.map(|w| w.end),
        minutes,
        reason: None,
        decided_at: None,
    }
}

/// The day's open overtime in one row, less what was refused before it was worked: the person has
/// had that answer. Clock times are given for a single stretch; hours typed without them have none.
pub(super) fn waiting(
    date: Date,
    day: &Evaluated,
    decisions: &DayDecisions,
) -> Option<OwnOvertime> {
    let length = |w: &Window| u32::from(w.end - w.start);
    let refused = decisions.rejected.iter().map(|(_, w, _)| w);
    if day.declared {
        let refused = refused.map(length).sum();
        let open = day.recognition.excess_open.saturating_sub(refused);
        return (open > 0).then(|| row(date, Status::Waiting, None, open));
    }
    let mut open: Vec<Window> = day
        .intervals
        .iter()
        .filter(|i| {
            matches!(
                i.reason_code,
                IntervalReason::OpenOvertime | IntervalReason::HolidayWork
            )
        })
        .map(|i| Window {
            start: i.start,
            end: i.end,
        })
        .collect();
    for cut in refused {
        let sides = open.iter().flat_map(|w| {
            let before = (w.start, w.end.min(cut.start));
            [before, (w.start.max(cut.end), w.end)]
        });
        open = sides
            .filter(|(start, end)| start < end)
            .map(|(start, end)| Window { start, end })
            .collect();
    }
    let only = (open.len() == 1).then(|| open[0]);
    (!open.is_empty()).then(|| {
        let minutes = open.iter().map(length).sum();
        row(date, Status::Waiting, only, minutes)
    })
}

/// The day's decisions in force over a window, each with its evidence's id.
pub(super) fn windows(
    date: Date,
    decisions: &DayDecisions,
) -> impl Iterator<Item = (Uuid, OwnOvertime)> {
    let approved = decisions.approved_sources.iter();
    let approved = approved.map(|(_, id, w, _)| (*id, Status::Approved, *w));
    let rejected = decisions.rejected.iter();
    let rejected = rejected.map(|(id, w, _)| (*id, Status::Rejected, *w));
    let not_work = decisions.not_work_sources.iter();
    let not_work = not_work.map(|(_, id, w)| (*id, Status::NotWork, *w));
    approved
        .chain(rejected)
        .chain(not_work)
        .map(move |(id, status, w)| (id, row(date, status, Some(w), u32::from(w.end - w.start))))
}

pub(super) async fn approved_minutes(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    date: Date,
    entry: Option<Uuid>,
) -> Result<Vec<OwnOvertime>, ScheduleStoreError> {
    let approvals = minutes_approvals(tx, org, employee, date).await?;
    Ok(approvals
        .into_iter()
        .filter(|a| a.cancels_id.is_none() && !a.cancelled && Some(a.entry_id) == entry)
        .map(|a| OwnOvertime {
            reason: written(a.reason),
            decided_at: Some(a.recorded_at),
            ..row(date, Status::Approved, None, a.minutes.unsigned_abs())
        })
        .collect())
}

pub(super) async fn with_reasons(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    decided: Vec<(Uuid, OwnOvertime)>,
) -> Result<Vec<OwnOvertime>, sqlx::Error> {
    let ids: Vec<Uuid> = decided.iter().map(|(id, _)| *id).collect();
    let rows: Vec<(Uuid, Option<String>, OffsetDateTime)> = sqlx::query_as(
        "SELECT id, decision_reason, recorded_at FROM attendance_overtime_approvals \
         WHERE org_id = $1 AND id = ANY($2) \
         UNION ALL SELECT id, reason, resolved_at FROM attendance_exception_resolutions \
         WHERE org_id = $1 AND id = ANY($2)",
    )
    .bind(org)
    .bind(&ids)
    .fetch_all(tx.as_mut())
    .await?;
    let mut why: HashMap<_, _> = rows.into_iter().map(|(id, r, at)| (id, (r, at))).collect();
    Ok(decided
        .into_iter()
        .map(|(id, mut row)| {
            if let Some((reason, at)) = why.remove(&id) {
                (row.reason, row.decided_at) = (reason.and_then(written), Some(at));
            }
            row
        })
        .collect())
}

/// The corrections and removals still in force, newest first, each beside what it replaced.
pub(super) fn corrections(
    history: Vec<(Date, EntryRead)>,
    kinds: &HashMap<Date, DayKind>,
) -> Vec<OwnCorrection> {
    let shown = |date: &Date, entry: &EntryRead| {
        let kind = kinds.get(date).copied().unwrap_or(DayKind::NoSchedule);
        (entry.kind != EntryKind::Void).then(|| own_entry(as_shown(kind, entry.clone())))
    };
    history
        .iter()
        .filter(|(_, e)| !e.undone && matches!(e.source.as_str(), "CORRECTION" | "VOID"))
        .map(|(date, entry)| OwnCorrection {
            date: *date,
            before: history
                .iter()
                .find(|(_, e)| Some(e.id) == entry.supersedes_id)
                .and_then(|(_, e)| shown(date, e)),
            after: shown(date, entry),
            reason: entry.reason.clone(),
            corrected_at: entry.created_at,
        })
        .collect()
}
