//! Attendance record persistence (ATT S2): the day board, the month grid, one
//! person's month, and the batch writes (save, correction, record void, batch undo).
//! Errors share `ScheduleStoreError` and its codes.

mod board;
mod board_issues;
mod board_page;
mod cells;
pub(crate) mod day;
pub(crate) mod decisions;
mod edits;
pub(crate) mod entries;
mod grid;
mod grid_summary;
pub(crate) mod overtime;
mod overtime_holds;
mod overtime_register;
pub use overtime_holds::{payroll_overtime_holds, payroll_overtime_holds_for_employees};
mod overtime_source;
pub use overtime_source::{verify_overtime_component, verify_overtime_source};
pub(crate) mod roster;
mod save;
pub(crate) mod thresholds;

pub use board::{BoardAccessFuture, BoardQuery, BoardReadAccess, BoardReadTarget};
pub use grid::GridQuery;

pub const RECORDS_PAGE_LIMIT: usize = 200;

/// Explicit filters are resources and resolve to the board's workplace boundary.
pub(crate) fn authorize_filters(
    universe: &crate::schedule::universe::Universe,
    workplace: Option<uuid::Uuid>,
    unit: Option<uuid::Uuid>,
    access: &BoardReadAccess,
) -> Result<(), crate::schedule::ScheduleStoreError> {
    use console_attendance_domain::schedule::Level;
    for (kind, id) in [(Level::Workplace, workplace), (Level::Department, unit)] {
        if let Some(id) = id {
            let workplace = match kind {
                Level::Workplace => universe.org.workplaces.contains_key(&id).then_some(id),
                Level::Department => universe.org.workplace_of_unit(id),
                _ => None,
            }
            .ok_or(crate::schedule::ScheduleStoreError::NotFound(
                crate::schedule::codes::SCOPE_NOT_FOUND,
            ))?;
            if !access(BoardReadTarget::Scope(Level::Workplace, workplace))? {
                return Err(crate::schedule::ScheduleStoreError::Forbidden);
            }
        }
    }
    Ok(())
}
