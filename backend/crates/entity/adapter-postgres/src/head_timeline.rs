// SPDX-License-Identifier: LicenseRef-Proprietary
//! One PRIMARY head per target per day, whatever order appointments are recorded in.
//!
//! A row is in effect on `d` when `valid_from <= d <= valid_to` and its successor (if any)
//! starts after `d`; a row superseded on or before its own start never takes effect. The
//! runtime role may only update `valid_to` and `superseded_by`, so a row that must never take
//! effect is marked superseded by itself. A row cut short by a successor keeps the end it had
//! in its own right in `prior_valid_to`, which withdrawing that successor gives back.

use console_entity_application::Actor;
use console_entity_domain::head_appointments::HeadTargetKind;
use time::Date;
use uuid::Uuid;

use crate::{PgEntityError, Tx};

/// Serialize every appointment writer of one target. Org units share the key `lock_units`
/// takes, so a department batch and a head appointment queue on each other. A workplace's
/// row lock comes first, the order its head and closure writers already take.
pub(crate) async fn lock_target(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Uuid,
) -> Result<(), PgEntityError> {
    let prefix = match kind {
        HeadTargetKind::OrgUnit => "org_unit:",
        HeadTargetKind::Workplace => {
            sqlx::query("SELECT 1 FROM workplaces WHERE id = $1 FOR UPDATE")
                .bind(target)
                .execute(tx.as_mut())
                .await?;
            "workplace:"
        }
    };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1 || $2::text, 0))")
        .bind(prefix)
        .bind(target)
        .execute(tx.as_mut())
        .await?;
    Ok(())
}

/// [`lock_target`], and refuses a department outside `actor`'s right by the place it then has.
pub(crate) async fn lock_target_in_reach(
    tx: &mut Tx<'_>,
    actor: &Actor,
    kind: HeadTargetKind,
    target: Uuid,
) -> Result<(), PgEntityError> {
    lock_target(tx, kind, target).await?;
    if kind == HeadTargetKind::OrgUnit {
        crate::org_tree::require_reach(tx, actor, &[target]).await?;
    }
    Ok(())
}

/// Fit the just-inserted PRIMARY `id`, starting `from`, into the target's timeline: the
/// PRIMARY in effect on `from` (or starting that same day) ends the day before, and when a
/// later PRIMARY is already recorded the new one ends the day before that one starts.
pub(crate) async fn place_primary(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Uuid,
    from: Date,
    id: Uuid,
) -> Result<(), PgEntityError> {
    sqlx::query(
        "UPDATE org_unit_head_appointments a \
         SET valid_to = GREATEST(a.valid_from, $3::date - 1), superseded_by = $4, \
             prior_valid_to = CASE WHEN a.superseded_by IS NULL THEN a.valid_to ELSE a.prior_valid_to END \
         WHERE a.target_kind = $1 AND a.target_id = $2 AND a.id <> $4 AND a.head_role = 'PRIMARY' \
           AND a.valid_from <= $3 AND (a.valid_to IS NULL OR a.valid_to >= $3) \
           AND (a.superseded_by IS NULL OR (SELECT s.valid_from FROM org_unit_head_appointments s \
                                             WHERE s.id = a.superseded_by) > $3)",
    )
    .bind(kind.as_str())
    .bind(target)
    .bind(from)
    .bind(id)
    .execute(tx.as_mut())
    .await?;
    end_before_next(tx, kind, target, from, id).await
}

/// Withdraw the appointment `id` before it starts: it never takes effect, and each head it cut
/// short gets back the end it had in its own right, then ends where the next head that takes
/// effect starts.
pub(crate) async fn withdraw(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Uuid,
    id: Uuid,
) -> Result<(), PgEntityError> {
    let cut: Vec<(Uuid, Date)> = sqlx::query_as(
        "UPDATE org_unit_head_appointments \
         SET valid_to = prior_valid_to, superseded_by = NULL, prior_valid_to = NULL \
         WHERE target_kind = $1 AND target_id = $2 AND superseded_by = $3 AND id <> $3 \
         RETURNING id, valid_from",
    )
    .bind(kind.as_str())
    .bind(target)
    .bind(id)
    .fetch_all(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE org_unit_head_appointments SET valid_to = valid_from, superseded_by = id WHERE id = $1",
    )
    .bind(id)
    .execute(tx.as_mut())
    .await?;
    for (row, from) in cut {
        end_before_next(tx, kind, target, from, row).await?;
    }
    Ok(())
}

/// End the PRIMARY `id`, starting `from`, the day before the next PRIMARY that takes effect
/// after it, when it would otherwise run into that one.
async fn end_before_next(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Uuid,
    from: Date,
    id: Uuid,
) -> Result<(), PgEntityError> {
    sqlx::query(
        "WITH next AS ( \
           SELECT n.id, n.valid_from FROM org_unit_head_appointments n \
           WHERE n.target_kind = $1 AND n.target_id = $2 AND n.id <> $4 AND n.head_role = 'PRIMARY' \
             AND n.valid_from > $3 \
             AND (n.superseded_by IS NULL OR (SELECT s.valid_from FROM org_unit_head_appointments s \
                                               WHERE s.id = n.superseded_by) > n.valid_from) \
           ORDER BY n.valid_from, n.created_at LIMIT 1) \
         UPDATE org_unit_head_appointments a \
         SET valid_to = next.valid_from - 1, superseded_by = next.id, \
             prior_valid_to = CASE WHEN a.superseded_by IS NULL THEN a.valid_to ELSE a.prior_valid_to END \
         FROM next WHERE a.id = $4 AND (a.valid_to IS NULL OR a.valid_to >= next.valid_from)",
    )
    .bind(kind.as_str())
    .bind(target)
    .bind(from)
    .bind(id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// End a department's heads when it is dissolved on `on`: in office until the day before,
/// and a head scheduled to start later never does.
///
/// # Errors
/// Database faults.
pub async fn end_unit_heads_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    unit: Uuid,
    on: Date,
) -> Result<(), PgEntityError> {
    end_from(tx, HeadTargetKind::OrgUnit, unit, on, true, true).await
}

/// End the target's heads from `on`: each row reaching `on` ends the day before, and that end
/// becomes its own, so withdrawing a successor never reopens it. A row that starts on or after
/// `on` never takes effect. `later` also ends rows scheduled to start
/// after `on` (a closure); without it only the rows in effect on `on` end (a legacy clear,
/// which cannot see a scheduled successor). `all_roles` ends co-heads and acting heads too.
pub(crate) async fn end_from(
    tx: &mut Tx<'_>,
    kind: HeadTargetKind,
    target: Uuid,
    on: Date,
    later: bool,
    all_roles: bool,
) -> Result<(), PgEntityError> {
    sqlx::query(
        "UPDATE org_unit_head_appointments a \
         SET valid_to = GREATEST(a.valid_from, $3::date - 1), \
             superseded_by = CASE WHEN a.valid_from >= $3 THEN a.id ELSE a.superseded_by END, \
             prior_valid_to = CASE WHEN a.superseded_by IS NOT NULL THEN GREATEST(a.valid_from, $3::date - 1) END \
         WHERE a.target_kind = $1 AND a.target_id = $2 AND ($5 OR a.head_role = 'PRIMARY') \
           AND (a.valid_to IS NULL OR a.valid_to >= $3) AND ($4 OR a.valid_from <= $3) \
           AND (a.superseded_by IS NULL OR (SELECT s.valid_from FROM org_unit_head_appointments s \
                                             WHERE s.id = a.superseded_by) > GREATEST(a.valid_from, $3))",
    )
    .bind(kind.as_str())
    .bind(target)
    .bind(on)
    .bind(later)
    .bind(all_roles)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
