// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a judged cell writes, and the entry it would be.

use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::{Declared, EntryKind, Resolved};
use console_attendance_domain::schedule::{DayPlan, Window};
use uuid::Uuid;

use super::break_prefill::floor_break;
use crate::schedule::universe::Universe;

/// What a judged cell writes.
pub(crate) struct Write {
    pub kind: EntryKind,
    pub segments: Vec<Window>,
    pub declared: Option<Declared>,
    pub break_minutes: Option<u16>,
    pub gap_minutes: Option<u16>,
}

impl Write {
    /// `hours`: hours entry is released, and with it the break a save adds on a day with no
    /// work schedule.
    pub(super) fn of(
        plan: &DayPlan,
        (kind, segments, declared, gap_minutes): Resolved,
        hours: bool,
        u: &Universe,
        date: time::Date,
    ) -> Self {
        // A break typed with the times is the break of that day: none is added to it.
        let typed = segments.len() == 1 && gap_minutes.is_some();
        let break_minutes = (hours && !typed)
            .then(|| floor_break(plan, kind, &segments, u, date))
            .flatten();
        Self {
            kind,
            segments,
            declared,
            break_minutes,
            gap_minutes,
        }
    }

    /// Whether `e` already stores these times or hours, however its break is read.
    pub(super) fn repeats(&self, e: &EntryRead) -> bool {
        e.kind == self.kind
            && e.segments == self.segments
            && e.declared == self.declared
            && e.break_minutes == self.break_minutes
    }

    /// The entry as a read would return it, before it is saved.
    pub(super) fn draft(&self) -> EntryRead {
        EntryRead {
            id: Uuid::nil(),
            batch_id: Uuid::nil(),
            kind: self.kind,
            segments: self.segments.clone(),
            declared: self.declared,
            break_minutes: self.break_minutes,
            break_added: false,
            gap_minutes: self.gap_minutes,
            source: String::new(),
            evidence_kind: String::new(),
            reason: None,
            supersedes_id: None,
            undone: false,
            created_at: time::OffsetDateTime::UNIX_EPOCH,
            created_by_name: String::new(),
        }
    }
}
