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

/// Retires the placements at the removed workplace or legal entity that a voided person still holds
/// (written before voids withdrew placements): superseded, as the void itself does, and never
/// copied elsewhere, so they hold neither a move nor a cancel. A record the session cannot see
/// counts as voided: on employees, RLS is org_isolation plus the restrictive hide_voided, so within
/// the tenant a hidden row can only be a voided one. Re-check this if another policy is added.
/// Returns how many.
///
/// # Errors
/// Database faults.
pub async fn retire_voided_placements_in_tx(
    tx: &mut Tx<'_>,
    org: Uuid,
    place: RemovedPlace,
) -> Result<u64, PgEntityError> {
    let Some((column, id)) = place.column() else {
        return Ok(0);
    };
    let done = sqlx::query(
        "UPDATE employment_assignments a SET superseded_at = now() \
          WHERE a.org_id = $3 AND a.superseded_at IS NULL \
            AND (a.workplace_id = $1 OR $2 AND (a.legal_entity_id = $1 \
                 OR a.workplace_id IN (SELECT w.id FROM workplaces w \
                                        WHERE w.org_id = $3 AND w.legal_entity_id = $1))) \
            AND NOT EXISTS (SELECT 1 FROM employees e WHERE e.org_id = a.org_id \
                              AND e.id = a.employee_id AND e.employment_status <> 'VOIDED')",
    )
    .bind(id)
    .bind(column == "legal_entity_id")
    .bind(org)
    .execute(tx.as_mut())
    .await?;
    Ok(done.rows_affected())
}

/// Re-points every placement at the removed workplace (or at any workplace of the removed legal
/// entity) to workplace `to`, as a correction of where the person works: setup dates nothing, so
/// the replacement keeps each placement's period, as mapping an imported company does. A legal
/// entity's placements take `to`'s legal entity with them (the caller re-points the open
/// employments there too). Returns the people moved and `to`'s legal entity.
///
/// # Errors
/// 422 on `move_to_workplace_id` (`move_target_invalid`) when `to` is inside the removed place,
/// 409 `removal_needs_group_transfer` when a workplace's placement would move to another legal
/// entity (only a legal entity's removal moves people across),
/// 409 `removal_placement_unmapped` when a placement names no legal entity yet,
/// 409 `removal_people_changed` when a placement there belongs to someone not in `people`,
/// `workplace_not_open` / `workplace_not_open_on_date` from the open-workplace check, or
/// database faults.
pub async fn repoint_placements_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    place: RemovedPlace,
    to: Uuid,
    people: &[Uuid],
) -> Result<(Vec<Uuid>, Uuid), PgEntityError> {
    let Some((column, id)) = place.column() else {
        return Ok((Vec::new(), to));
    };
    let whole_entity = column == "legal_entity_id";
    let org = *actor.org.as_uuid();
    let entity = crate::employment_moves::open_workplace_entity(tx.as_mut(), org, to, None).await?;
    if to == id || (whole_entity && entity == id) {
        return Err(Refusal::field("move_to_workplace_id", "move_target_invalid").into());
    }
    let rows: Vec<(Uuid, Uuid, time::Date, Option<Uuid>)> = sqlx::query_as(
        "SELECT a.id, a.employee_id, a.valid_from, a.legal_entity_id FROM employment_assignments a \
          WHERE a.org_id = $3 AND a.superseded_at IS NULL \
            AND (a.workplace_id = $1 OR $2 AND (a.legal_entity_id = $1 \
                 OR a.workplace_id IN (SELECT w.id FROM workplaces w \
                                        WHERE w.org_id = $3 AND w.legal_entity_id = $1))) \
          ORDER BY a.employee_id, a.valid_from FOR UPDATE OF a",
    )
    .bind(id)
    .bind(whole_entity)
    .bind(org)
    .fetch_all(tx.as_mut())
    .await?;
    // Only the people the caller locked and counted move: someone placed here since was neither.
    if rows
        .iter()
        .any(|(_, employee, ..)| !people.contains(employee))
    {
        return Err(Refusal::conflict(
            "removal_people_changed",
            "the people there changed since the dialog read them; read again",
        )
        .into());
    }
    // A migrated placement may name a workplace and no legal entity yet: nothing says which.
    if rows.iter().any(|(.., from_entity)| from_entity.is_none()) {
        return Err(Refusal::conflict(
            "removal_placement_unmapped",
            "a placement here has no legal entity yet; map it before moving the people",
        )
        .into());
    }
    // An employment belongs to its legal entity: out of a workplace, moving people to another
    // entity is a group transfer. A legal entity's removal re-points its employments instead.
    if !whole_entity
        && rows
            .iter()
            .any(|(.., from_entity)| *from_entity != Some(entity))
    {
        return Err(Refusal::conflict(
            "removal_needs_group_transfer",
            "the workplace belongs to another legal entity; move the people with a group transfer",
        )
        .into());
    }
    let mut moved = Vec::with_capacity(rows.len());
    for (row, employee, from, _) in rows {
        crate::employment_moves::open_workplace_entity(tx.as_mut(), org, to, Some(from)).await?;
        sqlx::query(
            "UPDATE employment_assignments SET superseded_at = now() WHERE org_id = $2 AND id = $1",
        )
        .bind(row)
        .bind(org)
        .execute(tx.as_mut())
        .await?;
        // The replacement keeps the period and its employment, and takes a fresh command id,
        // since one command writes one row per employee.
        sqlx::query(
            "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
               valid_from, valid_to, cause, employment_id, actor_id, command_id) \
             SELECT org_id, employee_id, $5, $2, valid_from, valid_to, 'CORRECTION', \
               employment_id, $3, gen_random_uuid() \
               FROM employment_assignments WHERE org_id = $4 AND id = $1",
        )
        .bind(row)
        .bind(to)
        .bind(*actor.user.as_uuid())
        .bind(org)
        .bind(entity)
        .execute(tx.as_mut())
        .await?;
        if moved.last() != Some(&employee) {
            moved.push(employee);
        }
    }
    Ok((moved, entity))
}

/// What a start over finds standing before it voids it: legal entities, workplaces and
/// departments (units that are not a workplace's own).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Structure {
    pub legal_entities: i64,
    pub workplaces: i64,
    pub departments: i64,
}

/// The live departments: every unit not dissolved that is not a workplace's own.
const DEPARTMENTS: &str = "WITH heads AS (SELECT DISTINCT ON (org_unit_id) org_unit_id, attributes \
       FROM org_unit_revisions ORDER BY org_unit_id, version DESC) \
     SELECT org_unit_id FROM heads WHERE attributes->>'status' IS DISTINCT FROM 'dissolved' \
       AND attributes->>'kind' IS DISTINCT FROM 'site' ORDER BY org_unit_id";

/// Counts what [`void_structure_in_tx`] would void.
///
/// # Errors
/// Database faults.
pub async fn structure_in_tx(tx: &mut Tx<'_>) -> Result<Structure, PgEntityError> {
    let (legal_entities, workplaces): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM legal_entities WHERE voided_at IS NULL), \
                (SELECT count(*) FROM workplaces WHERE voided_at IS NULL)",
    )
    .fetch_one(tx.as_mut())
    .await?;
    let departments: Vec<Uuid> = sqlx::query_scalar(DEPARTMENTS)
        .fetch_all(tx.as_mut())
        .await?;
    Ok(Structure {
        legal_entities,
        workplaces,
        departments: i64::try_from(departments.len()).unwrap_or(i64::MAX),
    })
}

/// Start over's structure step, once nobody is left: every department still standing is dissolved
/// as a voided workplace's units are (deepest first), then every legal entity is voided as a setup
/// removal voids one (its registrations, workplaces and their own units with it, voided people's
/// stale placements retired first). Returns the audit events.
///
/// # Errors
/// The void's refusals, or database faults.
pub async fn void_structure_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    reason: &str,
    port: &dyn crate::OrgUnitSetupWritePort,
) -> Result<Vec<console_kernel_core::AuditEvent>, PgEntityError> {
    let org = *actor.org.as_uuid();
    let departments: Vec<Uuid> = sqlx::query_scalar(DEPARTMENTS)
        .fetch_all(tx.as_mut())
        .await?;
    let today = crate::today_kst(tx).await?;
    for unit in crate::org_tree::subtree(tx, &departments).await? {
        let Some(head) = crate::org_tree::head(tx, unit).await? else {
            continue;
        };
        let mut attributes = head.attributes;
        attributes["status"] = serde_json::json!("dissolved");
        attributes["effective_from"] = serde_json::json!(today.to_string());
        port.write(
            tx,
            actor.org,
            actor.user,
            Uuid::new_v4(),
            Some(unit),
            attributes,
        )
        .await
        .map_err(crate::org_units::port_refusal)?;
    }
    sqlx::query(
        "UPDATE org_unit_placements SET valid_to = GREATEST($2, valid_from + 1) \
          WHERE org_unit_id = ANY($1) AND valid_to IS NULL",
    )
    .bind(&departments)
    .bind(today)
    .execute(tx.as_mut())
    .await?;
    let entities: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM legal_entities WHERE voided_at IS NULL ORDER BY id")
            .fetch_all(tx.as_mut())
            .await?;
    for id in &entities {
        retire_voided_placements_in_tx(tx, org, RemovedPlace::Entity(*id)).await?;
    }
    crate::void_drafts_in_tx(tx, actor, (&entities, &[]), reason, port).await
}
