// SPDX-License-Identifier: LicenseRef-Proprietary
//! What is said of one cell of a save: what it writes, or why not.
use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::{
    CellPreview, Conflict, EntryRead, MarkCounts, SaveAdjustment,
};
use console_attendance_domain::records::{Declared, EntryKind};
use console_attendance_domain::schedule::Window;

use crate::schedule::ScheduleStoreError;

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
