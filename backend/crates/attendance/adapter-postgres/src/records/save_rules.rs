// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a save checks and reports across its cells: each person-day is sent at most once,
//! a cell that cannot be written refuses the whole save, typed overtime is approved in the
//! caller's name only as the preview showed it, and the marks it closes and opens are counted.

use std::collections::{BTreeMap, HashSet};

use console_attendance_application::CallerScope;
use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::{CellPreview, Conflict, MarkCounts};
use console_attendance_domain::records::EntryKind;
use console_kernel_core::AuditEvent;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::BoardAccessFuture;
use super::cells::{Judged, Outcome};
use crate::schedule::{ScheduleStoreError, codes};

/// The person-days sent more than once: no one value can be saved for them.
pub(crate) fn sent_twice(cells: &[CellInput]) -> HashSet<(Uuid, time::Date)> {
    let mut seen = HashSet::new();
    cells
        .iter()
        .map(|c| (c.employee_id, c.work_date))
        .filter(|d| !seen.insert(*d))
        .collect()
}

/// The person-days a batch writes as declared hours.
fn is_declared_write(j: &Judged) -> bool {
    matches!(&j.outcome, Outcome::Write(w) if w.kind == EntryKind::Declared)
}

fn declared_days(judged: &[Judged]) -> Vec<(Uuid, time::Date)> {
    judged
        .iter()
        .filter(|j| is_declared_write(j))
        .map(|j| (j.cell.employee_id, j.cell.work_date))
        .collect()
}

/// Approves the typed overtime a save leaves open where the caller may approve it, and only
/// as the preview showed: each cell carries the minutes it was shown, and a save that would
/// approve another amount is refused whole.
pub(crate) async fn approve_as_shown<F>(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    judged: &[Judged],
    approve: F,
) -> Result<Vec<AuditEvent>, ScheduleStoreError>
where
    F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a> + Send,
{
    let (events, approved) =
        super::overtime_declared::approve_typed(tx, caller, &declared_days(judged), approve)
            .await?;
    let shown: BTreeMap<_, _> = judged
        .iter()
        .filter(|j| j.cell.approves_minutes > 0)
        .map(|j| {
            (
                (j.cell.employee_id, j.cell.work_date),
                j.cell.approves_minutes,
            )
        })
        .collect();
    if shown != approved {
        return Err(ScheduleStoreError::Conflict(codes::APPROVAL_CHANGED));
    }
    Ok(events)
}

/// The preview's figure per cell: what `approve_as_shown` approves for it, by the same rule.
pub(crate) async fn show_approvals<F>(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    judged: &mut [Judged],
    approve: F,
) -> Result<(), ScheduleStoreError>
where
    F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a> + Send,
{
    let days = declared_days(judged);
    let Some((_, days)) = super::overtime_declared::approvable(tx, caller, &days, approve).await?
    else {
        return Ok(());
    };
    for j in judged {
        let key = (j.cell.employee_id, j.cell.work_date);
        if is_declared_write(j) && days.iter().any(|(e, d, _)| (*e, *d) == key) {
            j.preview.approves_minutes = j
                .preview
                .after
                .as_ref()
                .map_or(0, |a| a.recognition.excess_open);
        }
    }
    Ok(())
}

/// Marks a set of judged cells would close and open, by tone.
pub(crate) fn deltas(judged: &[Judged]) -> (MarkCounts, MarkCounts) {
    let (mut closes, mut opens) = (MarkCounts::default(), MarkCounts::default());
    for j in judged {
        closes.blocking += (j.before.blocking - j.after.blocking).max(0);
        closes.decision += (j.before.decision - j.after.decision).max(0);
        closes.info += (j.before.info - j.after.info).max(0);
        opens.blocking += (j.after.blocking - j.before.blocking).max(0);
        opens.decision += (j.after.decision - j.before.decision).max(0);
        opens.info += (j.after.info - j.before.info).max(0);
    }
    (closes, opens)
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
