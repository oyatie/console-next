// SPDX-License-Identifier: LicenseRef-Proprietary
//! What is said of one cell of a save: what it writes, or why not.
use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::{
    CellPreview, EntryRead, MarkCounts, SaveAdjustment,
};
use console_attendance_domain::records::{Declared, EntryKind};
use console_attendance_domain::schedule::Window;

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
