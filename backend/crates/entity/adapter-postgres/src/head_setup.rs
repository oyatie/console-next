// SPDX-License-Identifier: LicenseRef-Proprietary
//! Heads entered during setup. Setup records who heads a place, not the day it was typed: they
//! are in office from the later of the place's first day and their own start, and the head they
//! replace, or who is cleared, was entered by mistake.

use console_entity_domain::head_appointments::HeadTargetKind;
use time::Date;
use uuid::Uuid;

use crate::head_timeline::{end_from, lock_target, withdraw};
use crate::{PgEntityError, Tx};

/// The PRIMARY in office on `on`: the appointment, its holder and its first day.
async fn in_office(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Uuid,
    on: Date,
) -> Result<Option<(Uuid, Uuid, Date)>, PgEntityError> {
    Ok(sqlx::query_as(
        "SELECT a.id, a.employee_id, a.valid_from FROM org_unit_head_appointments a \
         LEFT JOIN org_unit_head_appointments s ON s.id = a.superseded_by \
         WHERE a.target_kind = $1 AND a.target_id = $2 AND a.head_role = 'PRIMARY' \
           AND a.valid_from <= $3 AND (a.valid_to IS NULL OR a.valid_to >= $3) \
           AND (a.superseded_by IS NULL OR s.valid_from > $3) LIMIT 1",
    )
    .bind(kind.as_str())
    .bind(target)
    .bind(on)
    .fetch_optional(tx.as_mut())
    .await?)
}

/// Take back the head in office `today` when `head` is another (`None`: nobody), and give the first
/// day of `head` at a place that opens on `opens`: after every term that was given its own dates,
/// and never after `today`.
pub(crate) async fn change(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Option<Uuid>,
    opens: Option<Date>,
    head: Option<Uuid>,
    today: Date,
) -> Result<Date, PgEntityError> {
    if let Some(target) = target {
        lock_target(tx, kind, target).await?;
        match in_office(tx, kind, target, today).await? {
            Some((_, holder, from)) if Some(holder) == head => return Ok(from),
            Some((_, _, from)) => end_from(tx, kind, target, from, false, false).await?,
            None => {}
        }
    }
    let Some(head) = head else {
        return Ok(today);
    };
    let (free, hired): (Option<Date>, Option<Date>) = sqlx::query_as(
        "SELECT (SELECT max(valid_to) + 1 FROM org_unit_head_appointments \
                 WHERE target_kind = $1 AND target_id = $2 AND head_role = 'PRIMARY' \
                   AND superseded_by IS DISTINCT FROM id), \
                (SELECT hire_on FROM employees WHERE id = $3)",
    )
    .bind(kind.as_str())
    .bind(target)
    .bind(head)
    .fetch_one(tx.as_mut())
    .await?;
    let first = [opens, free, hired].into_iter().flatten().max();
    Ok(first.map_or(today, |day| day.min(today)))
}

/// Undo the change that put `head` in office: their term never takes effect, and one it cut short
/// has its own end back.
pub(crate) async fn undo(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Uuid,
    head: Uuid,
    today: Date,
) -> Result<(), PgEntityError> {
    lock_target(tx, kind, target).await?;
    match in_office(tx, kind, target, today).await? {
        Some((id, holder, _)) if holder == head => withdraw(tx, kind, target, id).await,
        _ => Ok(()),
    }
}
