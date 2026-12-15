// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup removal of a department, workplace or legal entity that still has people (the HR
//! command drives it, in its own transaction): the units the removal ends, with their names, and
//! the placements it re-points when the people move to another workplace.

use console_entity_application::Actor;
use console_entity_domain::Refusal;
use uuid::Uuid;

use crate::{PgEntityError, Tx};

/// The place a setup removal ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovedPlace {
    Unit(Uuid),
    Workplace(Uuid),
    Entity(Uuid),
}

impl RemovedPlace {
    /// The placement column the place answers to (`None` for a department).
    const fn column(self) -> Option<(&'static str, Uuid)> {
        match self {
            Self::Unit(_) => None,
            Self::Workplace(id) => Some(("workplace_id", id)),
            Self::Entity(id) => Some(("legal_entity_id", id)),
        }
    }
}

/// The units the removal ends, locked, each with the name its people keep as the department they
/// came from: a department and the departments under it, or a workplace's (every workplace's, for
/// a legal entity) own unit and every department under it. A workplace's own unit gives an empty
/// name: its people had no department.
///
/// # Errors
/// `org_unit_not_found`, `site_is_a_workplace` (a department removal named a workplace's own
/// unit), or database faults.
pub async fn removal_units_in_tx(
    tx: &mut Tx<'_>,
    place: RemovedPlace,
) -> Result<Vec<(Uuid, String)>, PgEntityError> {
    let roots = match place {
        RemovedPlace::Unit(id) => {
            crate::org_usage::department(tx, id).await?;
            vec![id]
        }
        RemovedPlace::Workplace(id) => crate::site_unit::site_units(tx, "workplace_id", id).await?,
        RemovedPlace::Entity(id) => crate::site_unit::site_units(tx, "legal_entity_id", id).await?,
    };
    let units = crate::org_tree::subtree(tx, &roots).await?;
    crate::org_tree::lock_units(tx, &units).await?;
    let mut named = Vec::with_capacity(units.len());
    for unit in units {
        if let Some(head) = crate::org_tree::head(tx, unit).await? {
            let name = if head.kind() == "site" {
                ""
            } else {
                head.name()
            };
            named.push((unit, name.to_owned()));
        }
    }
    Ok(named)
}

/// Re-points every placement at the removed workplace (or at any workplace of the removed legal
/// entity) to workplace `to`, as a correction of where the person works: setup dates nothing, so
/// the replacement keeps each placement's period, as mapping an imported company does. Returns
/// the people moved.
///
/// # Errors
/// 422 on `move_to_workplace_id` (`move_target_invalid`) when `to` is inside the removed place,
/// `workplace_not_open` / `workplace_not_open_on_date` from the open-workplace check, or
/// database faults.
pub async fn repoint_placements_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    place: RemovedPlace,
    to: Uuid,
) -> Result<Vec<Uuid>, PgEntityError> {
    let Some((column, id)) = place.column() else {
        return Ok(Vec::new());
    };
    let whole_entity = column == "legal_entity_id";
    let org = *actor.org.as_uuid();
    let entity = crate::employment_moves::open_workplace_entity(tx.as_mut(), org, to, None).await?;
    if to == id || (whole_entity && entity == id) {
        return Err(Refusal::field("move_to_workplace_id", "move_target_invalid").into());
    }
    let rows: Vec<(Uuid, Uuid, time::Date)> = sqlx::query_as(
        "SELECT a.id, a.employee_id, a.valid_from FROM employment_assignments a \
          WHERE a.superseded_at IS NULL \
            AND (a.workplace_id = $1 OR $2 AND (a.legal_entity_id = $1 \
                 OR a.workplace_id IN (SELECT w.id FROM workplaces w WHERE w.legal_entity_id = $1))) \
          ORDER BY a.employee_id, a.valid_from FOR UPDATE OF a",
    )
    .bind(id)
    .bind(whole_entity)
    .fetch_all(tx.as_mut())
    .await?;
    let mut moved = Vec::with_capacity(rows.len());
    for (row, employee, from) in rows {
        crate::employment_moves::open_workplace_entity(tx.as_mut(), org, to, Some(from)).await?;
        sqlx::query("UPDATE employment_assignments SET superseded_at = now() WHERE id = $1")
            .bind(row)
            .execute(tx.as_mut())
            .await?;
        // The replacement keeps the period; it stays in the employment period only within the
        // same legal entity (no writer moves a period across entities), and takes a fresh command
        // id, since one command writes one row per employee.
        sqlx::query(
            "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
               valid_from, valid_to, cause, employment_id, actor_id, command_id) \
             SELECT org_id, employee_id, $2, $3, valid_from, valid_to, 'CORRECTION', \
               CASE WHEN legal_entity_id = $2 THEN employment_id END, $4, gen_random_uuid() \
               FROM employment_assignments WHERE id = $1",
        )
        .bind(row)
        .bind(entity)
        .bind(to)
        .bind(*actor.user.as_uuid())
        .execute(tx.as_mut())
        .await?;
        if moved.last() != Some(&employee) {
            moved.push(employee);
        }
    }
    Ok(moved)
}
