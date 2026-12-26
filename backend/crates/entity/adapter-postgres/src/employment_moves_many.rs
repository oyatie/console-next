// SPDX-License-Identifier: LicenseRef-Proprietary
//! The moves of one day, for one person or for thousands: what a move asks of each person is read
//! and locked for all of them, each is judged alone, and the assignments are split together.
//! [`crate::employment_moves::move_in_tx`] is the same move of one person.

use std::collections::{BTreeMap, BTreeSet};

use console_kernel_core::{ErrorKind, KernelError};
use sqlx::{PgConnection, Row};
use time::Date;
use uuid::Uuid;

use crate::employment_moves::{
    MoveTarget, MoveWrite, Placement, internal, later_refusal, open_workplace_entity, placement,
};
use crate::employment_rows::{copy_with_end, supersede};

/// One person's move; `command_id` is the row's command, unique per person.
#[derive(Debug, Clone, Copy)]
pub struct Move {
    pub employee_id: Uuid,
    pub command_id: Uuid,
    pub to: MoveTarget,
}

/// The live assignment of each of `employees` that covers `on`, locked.
///
/// # Errors
/// Internal on a database fault.
pub async fn placements_on(
    conn: &mut PgConnection,
    org: Uuid,
    employees: &[Uuid],
    on: Date,
) -> Result<BTreeMap<Uuid, Placement>, KernelError> {
    let rows = sqlx::query(
        "SELECT employee_id, id, legal_entity_id, workplace_id, valid_from, valid_to FROM employment_assignments \
         WHERE org_id = $1 AND employee_id = ANY($2) AND superseded_at IS NULL AND valid_from <= $3 \
           AND (valid_to IS NULL OR valid_to > $3) ORDER BY employee_id FOR UPDATE",
    )
    .bind(org)
    .bind(employees)
    .bind(on)
    .fetch_all(&mut *conn)
    .await
    .map_err(internal)?;
    rows.iter()
        .map(|row| Ok((row.try_get("employee_id")?, placement(row)?)))
        .collect::<Result<_, sqlx::Error>>()
        .map_err(internal)
}

/// Moves each person to their target from `on`, splitting the assignment that covers the day.
/// Returns the people who cannot move, each with the refusal; the others have moved, so a caller
/// that wants all or nobody rolls back.
///
/// # Errors
/// Internal on a database fault. The refusals are 409 `employee_unassigned` (no legal entity ·
/// workplace recorded on `on`), 409 `assignment_after_move` (a later assignment exists), 409
/// `assignment_starts_on_move_date` (the placement starts that day: correct it instead) and those
/// of [`open_workplace_entity`].
pub async fn move_many_in_tx(
    conn: &mut PgConnection,
    (org, actor): (Uuid, Uuid),
    on: Date,
    moves: &[Move],
) -> Result<Vec<(Uuid, KernelError)>, KernelError> {
    let mut entities = BTreeMap::new();
    for workplace in moves.iter().map(|m| m.to.workplace_id) {
        if !entities.contains_key(&workplace) {
            let entity = match open_workplace_entity(conn, org, workplace, Some(on)).await {
                Err(fault) if fault.kind == ErrorKind::Internal => return Err(fault),
                judged => judged,
            };
            entities.insert(workplace, entity);
        }
    }
    let employees: Vec<Uuid> = moves.iter().map(|m| m.employee_id).collect();
    let later: BTreeSet<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM employment_assignments WHERE org_id = $1 AND employee_id = ANY($2) \
         AND superseded_at IS NULL AND valid_from > $3",
    )
    .bind(org)
    .bind(&employees)
    .bind(on)
    .fetch_all(&mut *conn)
    .await
    .map_err(internal)?
    .into_iter()
    .collect();
    let covering = placements_on(conn, org, &employees, on).await?;
    let (mut refused, mut moved, mut ended) = (Vec::new(), Vec::new(), Vec::new());
    for m in moves {
        let covering = covering.get(&m.employee_id).copied();
        let from = match judge(m, on, &entities[&m.to.workplace_id], &later, covering) {
            Ok(from) => from,
            Err(refusal) => {
                refused.push((m.employee_id, refusal));
                continue;
            }
        };
        if from.valid_to.is_none() {
            ended.push(from.id);
        } else {
            // An end already set (an exit) stays with the moved row; the covering row is shortened
            // by copy, under a fresh command id (one row per command and employee).
            // shortcut: one person at a time; together when thousands with a set end move at once.
            supersede(conn, org, from.id).await?;
            let split = MoveWrite {
                org_id: org,
                employee_id: m.employee_id,
                actor_id: actor,
                command_id: Uuid::new_v4(),
            };
            copy_with_end(conn, split, from.id, Some(on)).await?;
        }
        moved.push((m, from.valid_to));
    }
    if moved.is_empty() {
        return Ok(refused);
    }
    sqlx::query(
        "UPDATE employment_assignments SET valid_to = $3 WHERE org_id = $1 AND id = ANY($2)",
    )
    .bind(org)
    .bind(&ended)
    .bind(on)
    .execute(&mut *conn)
    .await
    .map_err(internal)?;
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, valid_to, cause, group_transfer_id, actor_id, command_id) \
         SELECT $1, employee, entity, workplace, $2, until, \
           CASE WHEN group_transfer IS NULL THEN 'TRANSFER' ELSE 'GROUP_TRANSFER' END, group_transfer, $3, command \
         FROM unnest($4::uuid[], $5::uuid[], $6::uuid[], $7::date[], $8::uuid[], $9::uuid[]) \
           r(employee, entity, workplace, until, group_transfer, command)",
    )
    .bind(org)
    .bind(on)
    .bind(actor)
    .bind(moved.iter().map(|(m, _)| m.employee_id).collect::<Vec<_>>())
    .bind(moved.iter().map(|(m, _)| m.to.legal_entity_id).collect::<Vec<_>>())
    .bind(moved.iter().map(|(m, _)| m.to.workplace_id).collect::<Vec<_>>())
    .bind(moved.iter().map(|(_, until)| *until).collect::<Vec<_>>())
    .bind(moved.iter().map(|(m, _)| m.to.group_transfer_id).collect::<Vec<_>>())
    .bind(moved.iter().map(|(m, _)| m.command_id).collect::<Vec<_>>())
    .execute(&mut *conn)
    .await
    .map_err(internal)?;
    Ok(refused)
}

/// The assignment the move splits, or why this person cannot move.
fn judge(
    m: &Move,
    on: Date,
    entity: &Result<Uuid, KernelError>,
    later: &BTreeSet<Uuid>,
    covering: Option<Placement>,
) -> Result<Placement, KernelError> {
    if entity.clone()? != m.to.legal_entity_id {
        return Err(
            KernelError::validation("the workplace belongs to another legal entity")
                .with_code("workplace_of_other_entity"),
        );
    }
    if later.contains(&m.employee_id) {
        return Err(later_refusal());
    }
    let covering = covering
        .filter(|p| p.legal_entity_id.is_some())
        .ok_or_else(|| {
            KernelError::conflict(
                "record the employee's legal entity and workplace before moving them",
            )
            .with_code("employee_unassigned")
        })?;
    if covering.valid_from == on {
        return Err(KernelError::conflict(
            "the employee's placement starts that day; correct it instead of moving them",
        )
        .with_code("assignment_starts_on_move_date"));
    }
    Ok(covering)
}
