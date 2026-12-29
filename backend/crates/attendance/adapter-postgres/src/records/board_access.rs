// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a reader of the records may see, asked once per place and person.
use std::pin::Pin;

use console_attendance_domain::schedule::Level;
use uuid::Uuid;

use crate::schedule::ScheduleStoreError;

/// Authorization port: the REST face loads Cedar facts inside this read transaction. `Position` is
/// about the people of a unit and workplace: a part of the staff record, which hours do not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoardReadTarget {
    Scope(Level, Uuid),
    Person { workplace: Option<Uuid> },
    Department { unit: Uuid, workplace: Uuid },
    Position(Option<Uuid>, Option<Uuid>),
    PeriodLocks,
}
pub type BoardReadAccess =
    Box<dyn Fn(BoardReadTarget) -> Result<bool, ScheduleStoreError> + Send + Sync>;
pub type BoardAccessFuture<'a> =
    Pin<Box<dyn Future<Output = Result<BoardReadAccess, ScheduleStoreError>> + Send + 'a>>;

/// Decides each distinct target once. A read asks per person and per day, and the answer (a
/// Cedar evaluation in the REST face) is the same for every row that shares a target, so the
/// cost follows the workplaces in reach rather than the tenant's people.
pub(crate) fn once_per_target(access: BoardReadAccess) -> BoardReadAccess {
    let decided = std::sync::Mutex::new(std::collections::HashMap::new());
    Box::new(move |target| {
        let known = decided
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&target)
            .copied();
        if let Some(allowed) = known {
            return Ok(allowed);
        }
        let allowed = access(target)?;
        decided
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(target, allowed);
        Ok(allowed)
    })
}
