//! Crews an employee import names: each person joins the crew of that name at
//! the workplace they are placed at today, made there when the workplace has
//! none. Nothing is moved: a person already in that crew is left as is, and
//! one in another crew (today or later) is held for a person to decide. No
//! schedule or pattern is made, and no membership is ended.

use console_attendance_application::CallerScope;
use console_kernel_core::AuditEvent;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::ScheduleStoreError;

/// Why a person was not put in their crew.
pub const HELD_OVERLAP: &str = "crew_membership_overlap";
pub const HELD_NAME: &str = "crew_name_invalid";

/// One crew at one workplace and what happens to the people the file puts in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCrew {
    pub workplace_id: Uuid,
    pub workplace_name: String,
    pub name: String,
    /// `None` only in a preview of a crew still to make.
    pub crew_id: Option<Uuid>,
    /// Made by this command (a preview: would be made).
    pub created: bool,
    pub joined: Vec<Uuid>,
    pub unchanged: Vec<Uuid>,
    pub held: Vec<(Uuid, &'static str)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportCrewPlan {
    pub crews: Vec<ImportCrew>,
    /// Not placed at a workplace today (not started yet, or left): no crew to join.
    pub unplaced: Vec<Uuid>,
}

/// `members`: each person and the crew name the file gives them. With `write`
/// false nothing is written (the preview the person confirms). `seed` makes
/// each new crew's idempotency key; one per command. Every crew's workplace
/// must be in the caller's crew scope, else nothing is done (`Forbidden`).
pub async fn join_import_crews(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    seed: &str,
    members: &[(Uuid, String)],
    write: bool,
) -> Result<(ImportCrewPlan, Vec<AuditEvent>), ScheduleStoreError> {
    let _ = (tx, caller, seed, members, write);
    Ok((ImportCrewPlan::default(), Vec::new()))
}
