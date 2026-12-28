// SPDX-License-Identifier: LicenseRef-Proprietary
//! Legacy-projection sync and valid-time active-head readers for head appointments.
//!
//! Head appointments are valid-time (`as_of`) records whose `valid_to` and `superseded_by` columns
//! are updated in place when an appointment ends or is replaced; readers therefore do not claim
//! bitemporal `known_at` semantics on this table.

use std::collections::HashMap;

use console_entity_application::{Actor, OrgUnitHeadAppointmentRef, OrgUnitHeadRef};
use console_entity_domain::Refusal;
use console_entity_domain::head_appointments::{HeadRole, HeadTargetKind};
use console_kernel_core::OrgId;
use serde_json::json;
use sqlx::Row;
use time::Date;
use uuid::Uuid;

use crate::closure::per_record;
use crate::head_setup::Start;
use crate::head_timeline::{end_from, lock_target, place_primary};
use crate::org_tree::{self, Head};
use crate::org_units::{OrgUnitSetupWritePort, port_refusal};
use crate::workplace::lock_workplace;
use crate::{PgEntityError, Tx};

/// Record or end the PRIMARY row when legacy details or workplace-head endpoints write. A head
/// re-saved unchanged is recorded again unless they head the target today: their own date may
/// lie inside a term that has since ended, and their new term starts today, not over it.
pub(crate) async fn sync_primary_appointment_in_tx(
    tx: &mut Tx<'_>,
    org_id: OrgId,
    target_kind: HeadTargetKind,
    target_id: Uuid,
    employee_id: Option<Uuid>,
    start: Start,
    actor_id: Option<Uuid>,
) -> Result<(), PgEntityError> {
    let effective_on = start.on;
    lock_target(tx, target_kind, target_id).await?;
    let Some(emp) = employee_id else {
        return end_from(tx, target_kind, target_id, effective_on, false, false).await;
    };
    let today = crate::today_kst(tx).await?;
    let (active, recorded): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM org_unit_head_appointments a \
         LEFT JOIN org_unit_head_appointments s ON s.id = a.superseded_by AND s.org_id = a.org_id \
         WHERE a.org_id = $1 AND a.target_kind = $2 AND a.target_id = $3 \
           AND a.head_role = 'PRIMARY' AND a.employee_id = $4 \
           AND a.valid_from <= $5 AND (a.valid_to IS NULL OR a.valid_to >= $5) \
           AND (a.superseded_by IS NULL OR s.valid_from > $5)), \
         EXISTS (SELECT 1 FROM org_unit_head_appointments \
         WHERE org_id = $1 AND target_kind = $2 AND target_id = $3 AND head_role = 'PRIMARY' \
           AND employee_id = $4 AND superseded_by IS DISTINCT FROM id)",
    )
    .bind(*org_id.as_uuid())
    .bind(target_kind.as_str())
    .bind(target_id)
    .bind(emp)
    .bind(effective_on.max(today))
    .fetch_one(tx.as_mut())
    .await?;
    if active {
        return Ok(());
    }
    let from = if recorded {
        effective_on.max(today)
    } else {
        effective_on
    };
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO org_unit_head_appointments \
         (id, org_id, target_kind, target_id, employee_id, head_role, valid_from, created_by, start_derived) \
         VALUES ($1, $2, $3, $4, $5, 'PRIMARY', $6, $7, $8)",
    )
    .bind(id)
    .bind(*org_id.as_uuid())
    .bind(target_kind.as_str())
    .bind(target_id)
    .bind(emp)
    .bind(from)
    .bind(actor_id)
    .bind(start.derived)
    .execute(tx.as_mut())
    .await?;
    place_primary(tx, target_kind, target_id, from, id).await
}

/// Load active head appointments for a batch of targets on valid-time date `as_of`.
pub(crate) async fn active_heads_for_targets_in_tx(
    tx: &mut Tx<'_>,
    target_kind: HeadTargetKind,
    target_ids: &[Uuid],
    as_of: Date,
) -> Result<HashMap<Uuid, Vec<OrgUnitHeadAppointmentRef>>, PgEntityError> {
    if target_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT a.id, a.target_id, a.employee_id, \
                console_employee_facts(a.org_id, a.employee_id)->>'legal_name' AS employee_name, \
                e.org_unit_id AS employee_org_unit_id, a.head_role, a.valid_from, a.valid_to, \
                a.acting_for_appointment_id \
         FROM org_unit_head_appointments a \
         LEFT JOIN employees e ON e.id = a.employee_id AND e.org_id = a.org_id \
         LEFT JOIN org_unit_head_appointments s ON s.id = a.superseded_by AND s.org_id = a.org_id \
         WHERE a.target_kind = $1 AND a.target_id = ANY($2) \
           AND a.valid_from <= $3 AND (a.valid_to IS NULL OR a.valid_to >= $3) \
           AND (a.superseded_by IS NULL OR s.valid_from > $3) \
         ORDER BY a.target_id, CASE a.head_role WHEN 'PRIMARY' THEN 0 WHEN 'CO_HEAD' THEN 1 ELSE 2 END, \
                  a.valid_from DESC, a.created_at DESC",
    )
    .bind(target_kind.as_str())
    .bind(target_ids)
    .bind(as_of)
    .fetch_all(tx.as_mut())
    .await?;
    let mut counts: HashMap<Uuid, usize> = HashMap::new();
    for r in &rows {
        *counts.entry(r.try_get("employee_id")?).or_default() += 1;
    }
    let mut out: HashMap<Uuid, Vec<OrgUnitHeadAppointmentRef>> = HashMap::new();
    for r in &rows {
        let target_id: Uuid = r.try_get("target_id")?;
        let employee_id: Uuid = r.try_get("employee_id")?;
        let emp_unit: Option<Uuid> = r.try_get("employee_org_unit_id")?;
        let Some(head_role) = HeadRole::parse(r.try_get::<String, _>("head_role")?.as_str()) else {
            continue;
        };
        let concurrent = counts.get(&employee_id).copied().unwrap_or(0) > 1
            || (target_kind == HeadTargetKind::OrgUnit && emp_unit != Some(target_id));
        out.entry(target_id)
            .or_default()
            .push(OrgUnitHeadAppointmentRef {
                id: r.try_get("id")?,
                employee_id,
                employee_name: r.try_get("employee_name")?,
                head_role,
                valid_from: r.try_get("valid_from")?,
                valid_to: r.try_get("valid_to")?,
                acting_for_appointment_id: r.try_get("acting_for_appointment_id")?,
                concurrent,
            });
    }
    Ok(out)
}

/// Each target with a head appointment that takes effect, with the first day one does. From that
/// day its head on a date is the PRIMARY in effect then: the legacy head columns move only when
/// a head is set for today, so they miss a scheduled start or end once its day comes. Before it,
/// the head is the one the target's own record held.
pub(crate) async fn targets_with_appointments_in_tx(
    tx: &mut Tx<'_>,
    target_kind: HeadTargetKind,
    target_ids: &[Uuid],
) -> Result<HashMap<Uuid, Date>, PgEntityError> {
    let firsts: Vec<(Uuid, Date)> = sqlx::query_as(
        "SELECT target_id, MIN(valid_from) FROM org_unit_head_appointments \
         WHERE target_kind = $1 AND target_id = ANY($2) AND superseded_by IS DISTINCT FROM id \
         GROUP BY target_id",
    )
    .bind(target_kind.as_str())
    .bind(target_ids)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(firsts.into_iter().collect())
}

/// The PRIMARY among a target's appointments in effect, as its head.
pub(crate) fn primary_head(heads: &[OrgUnitHeadAppointmentRef]) -> Option<OrgUnitHeadRef> {
    heads
        .iter()
        .find(|h| h.head_role == HeadRole::Primary)
        .map(|h| OrgUnitHeadRef {
            employee_id: h.employee_id,
            name: h.employee_name.clone(),
            since: Some(h.valid_from),
            concurrent: h.concurrent,
        })
}

pub(crate) async fn verify_writable_target(
    tx: &mut Tx<'_>,
    target_kind: HeadTargetKind,
    target_id: Uuid,
) -> Result<Option<Head>, PgEntityError> {
    match target_kind {
        HeadTargetKind::OrgUnit => {
            let head = org_tree::head(tx, target_id)
                .await?
                .filter(Head::active)
                .ok_or_else(|| Refusal::not_found("org_unit_not_found"))?;
            if head.kind() == "site" {
                return Err(Refusal::conflict(
                    "site_is_a_workplace",
                    "appoint the workplace head instead",
                )
                .with_remedy("revise_workplace")
                .into());
            }
            Ok(Some(head))
        }
        HeadTargetKind::Workplace => {
            let _ = lock_workplace(tx, target_id).await?;
            let closed: Option<Date> =
                sqlx::query_scalar("SELECT closed_on FROM workplaces WHERE id = $1")
                    .bind(target_id)
                    .fetch_one(tx.as_mut())
                    .await?;
            if closed.is_some() {
                return Err(Refusal::conflict(
                    "workplace_closed",
                    "cannot appoint a head on a closed workplace",
                )
                .into());
            }
            Ok(None)
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn sync_legacy_primary(
    tx: &mut Tx<'_>,
    actor: &Actor,
    target_kind: HeadTargetKind,
    target_id: Uuid,
    unit_head: Option<Head>,
    next: Option<(Uuid, Date)>,
    today: Date,
    appointment_id: Uuid,
    org_units: Option<&dyn OrgUnitSetupWritePort>,
) -> Result<(), PgEntityError> {
    if target_kind == HeadTargetKind::Workplace {
        let (emp, since) = next.map_or((None, None), |(e, d)| (Some(e), Some(d)));
        sqlx::query("UPDATE workplaces SET head_employee_id = $2, head_since = $3 WHERE id = $1")
            .bind(target_id)
            .bind(emp)
            .bind(since)
            .execute(tx.as_mut())
            .await?;
        return Ok(());
    }
    let (Some(head), Some(port)) = (unit_head, org_units) else {
        return Ok(());
    };
    let mut attrs = head.attributes.clone();
    match next {
        Some((emp, since)) => {
            if attrs["head_employee_id"] == json!(emp.to_string()) {
                return Ok(());
            }
            attrs["head_employee_id"] = json!(emp.to_string());
            attrs["head_since"] = json!(since.to_string());
        }
        None => {
            if let Some(map) = attrs.as_object_mut() {
                map.remove("head_employee_id");
                map.remove("head_since");
            }
        }
    }
    attrs["effective_from"] = json!(today.to_string());
    let cmd_id = actor
        .command_id
        .map_or(appointment_id, |base| per_record(base, appointment_id));
    port.write(tx, actor.org, actor.user, cmd_id, Some(target_id), attrs)
        .await
        .map_err(port_refusal)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn clear_legacy_if_matching(
    tx: &mut Tx<'_>,
    actor: &Actor,
    target_kind: HeadTargetKind,
    target_id: Uuid,
    unit_head: Option<Head>,
    employee_id: Uuid,
    today: Date,
    appointment_id: Uuid,
    org_units: Option<&dyn OrgUnitSetupWritePort>,
) -> Result<(), PgEntityError> {
    if target_kind == HeadTargetKind::Workplace {
        sqlx::query(
            "UPDATE workplaces SET head_employee_id = NULL, head_since = NULL \
             WHERE id = $1 AND head_employee_id = $2",
        )
        .bind(target_id)
        .bind(employee_id)
        .execute(tx.as_mut())
        .await?;
    } else if unit_head
        .as_ref()
        .is_some_and(|h| h.attributes["head_employee_id"] == json!(employee_id.to_string()))
    {
        sync_legacy_primary(
            tx,
            actor,
            target_kind,
            target_id,
            unit_head,
            None,
            today,
            appointment_id,
            org_units,
        )
        .await?;
    }
    Ok(())
}
