// SPDX-License-Identifier: LicenseRef-Proprietary
//! Transaction-scoped queries and writes for dated org-unit and workplace head appointments.

use console_entity_application::{
    Actor, AppointHeadRequest, OrgUnitHeadAppointment, OrgUnitHeadAppointmentList,
};
use console_entity_domain::Refusal;
use console_entity_domain::head_appointments::{
    HeadRole, HeadTargetKind, is_active_on, validate_appointment, validate_end_date,
};
use console_kernel_core::OrgId;
use sqlx::Row;
use time::Date;
use uuid::Uuid;

pub(crate) use crate::head_appointments_sync::{
    active_heads_for_targets_in_tx, sync_primary_appointment_in_tx,
};
use crate::head_appointments_sync::{
    clear_legacy_if_matching, supersede_prior_primary, sync_legacy_primary, verify_writable_target,
};
use crate::org_details::head_available;
use crate::org_tree::{self, Head};
use crate::org_units::OrgUnitSetupWritePort;
use crate::{PgEntityError, Tx, today_kst};

/// List active and historical head appointments for one target, ordered by role priority and start date.
///
/// # Errors
/// Database faults.
pub async fn list_heads_in_tx(
    tx: &mut Tx<'_>,
    org_id: OrgId,
    target_kind: HeadTargetKind,
    target_id: Uuid,
    as_of: Option<Date>,
) -> Result<OrgUnitHeadAppointmentList, PgEntityError> {
    let as_of = match as_of {
        Some(date) => date,
        None => today_kst(tx).await?,
    };
    let rows = sqlx::query(
        "SELECT a.id, a.target_kind, a.target_id, a.employee_id, e.name AS employee_name, \
                a.head_role, a.valid_from, a.valid_to, a.acting_for_appointment_id, \
                a.superseded_by, s.valid_from AS superseded_on, a.note, a.created_by \
         FROM org_unit_head_appointments a \
         LEFT JOIN employees e ON e.id = a.employee_id AND e.org_id = a.org_id \
         LEFT JOIN org_unit_head_appointments s ON s.id = a.superseded_by AND s.org_id = a.org_id \
         WHERE a.org_id = $1 AND a.target_kind = $2 AND a.target_id = $3 \
         ORDER BY CASE a.head_role WHEN 'PRIMARY' THEN 0 WHEN 'CO_HEAD' THEN 1 ELSE 2 END, \
                  a.valid_from DESC, a.created_at DESC",
    )
    .bind(*org_id.as_uuid())
    .bind(target_kind.as_str())
    .bind(target_id)
    .fetch_all(tx.as_mut())
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        items.push(row_to_appointment(row, as_of)?);
    }
    Ok(OrgUnitHeadAppointmentList { as_of, items })
}

/// Fetch one head appointment by id within `org_id`.
pub(crate) async fn fetch_appointment_in_tx(
    tx: &mut Tx<'_>,
    org_id: OrgId,
    appointment_id: Uuid,
    as_of: Date,
) -> Result<OrgUnitHeadAppointment, PgEntityError> {
    let row = sqlx::query(
        "SELECT a.id, a.target_kind, a.target_id, a.employee_id, e.name AS employee_name, \
                a.head_role, a.valid_from, a.valid_to, a.acting_for_appointment_id, \
                a.superseded_by, s.valid_from AS superseded_on, a.note, a.created_by \
         FROM org_unit_head_appointments a \
         LEFT JOIN employees e ON e.id = a.employee_id AND e.org_id = a.org_id \
         LEFT JOIN org_unit_head_appointments s ON s.id = a.superseded_by AND s.org_id = a.org_id \
         WHERE a.org_id = $1 AND a.id = $2",
    )
    .bind(*org_id.as_uuid())
    .bind(appointment_id)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or_else(|| Refusal::not_found("head_appointment_not_found"))?;
    row_to_appointment(&row, as_of)
}

/// Appoint a primary, co-head, or dated acting head inside an open transaction.
///
/// # Errors
/// Validation refusals, `org_unit_not_found`, `site_is_a_workplace`, `workplace_not_found`,
/// `workplace_closed`, `employee_id: head_unavailable`, or database faults.
pub async fn appoint_head_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    target_kind: HeadTargetKind,
    target_id: Uuid,
    cmd: &AppointHeadRequest,
    today: Date,
    org_units: Option<&dyn OrgUnitSetupWritePort>,
) -> Result<OrgUnitHeadAppointment, PgEntityError> {
    let valid = validate_appointment(
        cmd.head_role,
        cmd.valid_from.as_deref(),
        cmd.valid_to.as_deref(),
        cmd.acting_for_appointment_id,
        cmd.note.as_deref(),
        today,
    )?;
    let unit_head = verify_writable_target(tx, target_kind, target_id).await?;
    if !head_available(tx, cmd.employee_id).await? {
        return Err(Refusal::field("employee_id", "head_unavailable").into());
    }
    if let Some(parent_id) = valid.acting_for_appointment_id {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM org_unit_head_appointments \
             WHERE org_id = $1 AND id = $2 AND target_kind = $3 AND target_id = $4)",
        )
        .bind(*actor.org.as_uuid())
        .bind(parent_id)
        .bind(target_kind.as_str())
        .bind(target_id)
        .fetch_one(tx.as_mut())
        .await?;
        if !exists {
            return Err(
                Refusal::field("acting_for_appointment_id", "appointment_not_found").into(),
            );
        }
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO org_unit_head_appointments \
         (id, org_id, target_kind, target_id, employee_id, head_role, valid_from, valid_to, \
          acting_for_appointment_id, note, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(id)
    .bind(*actor.org.as_uuid())
    .bind(target_kind.as_str())
    .bind(target_id)
    .bind(cmd.employee_id)
    .bind(valid.head_role.as_str())
    .bind(valid.valid_from)
    .bind(valid.valid_to)
    .bind(valid.acting_for_appointment_id)
    .bind(&valid.note)
    .bind(*actor.user.as_uuid())
    .execute(tx.as_mut())
    .await?;
    if valid.head_role == HeadRole::Primary {
        supersede_prior_primary(tx, actor.org, target_kind, target_id, valid.valid_from, id)
            .await?;
        if is_active_on(valid.valid_from, valid.valid_to, None, today) {
            sync_legacy_primary(
                tx,
                actor,
                target_kind,
                target_id,
                unit_head,
                Some((cmd.employee_id, valid.valid_from)),
                today,
                id,
                org_units,
            )
            .await?;
        }
    }
    fetch_appointment_in_tx(tx, actor.org, id, today).await
}

/// End an existing head appointment on `valid_to` (defaults to today KST).
///
/// # Errors
/// `head_appointment_not_found`, `valid_to: valid_to_before_valid_from`, or database faults.
pub async fn end_head_in_tx(
    tx: &mut Tx<'_>,
    org_id: OrgId,
    appointment_id: Uuid,
    valid_to: Option<Date>,
    actor: &Actor,
    org_units: Option<&dyn OrgUnitSetupWritePort>,
) -> Result<OrgUnitHeadAppointment, PgEntityError> {
    let row = sqlx::query(
        "SELECT target_kind, target_id, employee_id, head_role, valid_from, \
                (SELECT s.valid_from FROM org_unit_head_appointments s \
                 WHERE s.id = a.superseded_by AND s.org_id = a.org_id) AS superseded_on \
         FROM org_unit_head_appointments a \
         WHERE a.org_id = $1 AND a.id = $2 FOR UPDATE",
    )
    .bind(*org_id.as_uuid())
    .bind(appointment_id)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or_else(|| Refusal::not_found("head_appointment_not_found"))?;
    let target_kind = HeadTargetKind::parse(row.try_get::<String, _>("target_kind")?.as_str())
        .ok_or_else(|| Refusal::not_found("head_appointment_not_found"))?;
    let target_id: Uuid = row.try_get("target_id")?;
    let employee_id: Uuid = row.try_get("employee_id")?;
    let head_role = HeadRole::parse(row.try_get::<String, _>("head_role")?.as_str())
        .ok_or_else(|| Refusal::not_found("head_appointment_not_found"))?;
    let valid_from: Date = row.try_get("valid_from")?;
    let superseded_on: Option<Date> = row.try_get("superseded_on")?;
    let today = today_kst(tx).await?;
    let end_date = valid_to.unwrap_or(today);
    validate_end_date(valid_from, end_date)?;
    sqlx::query(
        "UPDATE org_unit_head_appointments SET valid_to = $3 WHERE org_id = $1 AND id = $2",
    )
    .bind(*org_id.as_uuid())
    .bind(appointment_id)
    .bind(end_date)
    .execute(tx.as_mut())
    .await?;
    if head_role == HeadRole::Primary
        && !is_active_on(valid_from, Some(end_date), superseded_on, today)
    {
        let has_other_primary: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM org_unit_head_appointments a \
             LEFT JOIN org_unit_head_appointments s ON s.id = a.superseded_by AND s.org_id = a.org_id \
             WHERE a.org_id = $1 AND a.target_kind = $2 AND a.target_id = $3 \
               AND a.head_role = 'PRIMARY' AND a.valid_from <= $4 \
               AND (a.valid_to IS NULL OR a.valid_to >= $4) \
               AND (a.superseded_by IS NULL OR s.valid_from > $4))",
        )
        .bind(*org_id.as_uuid())
        .bind(target_kind.as_str())
        .bind(target_id)
        .bind(today)
        .fetch_one(tx.as_mut())
        .await?;
        if !has_other_primary {
            let unit_head = if target_kind == HeadTargetKind::OrgUnit {
                org_tree::head(tx, target_id).await?.filter(Head::active)
            } else {
                None
            };
            clear_legacy_if_matching(
                tx,
                actor,
                target_kind,
                target_id,
                unit_head,
                employee_id,
                today,
                appointment_id,
                org_units,
            )
            .await?;
        }
    }
    fetch_appointment_in_tx(tx, org_id, appointment_id, today).await
}

fn row_to_appointment(
    row: &sqlx::postgres::PgRow,
    as_of: Date,
) -> Result<OrgUnitHeadAppointment, PgEntityError> {
    let target_kind = HeadTargetKind::parse(row.try_get::<String, _>("target_kind")?.as_str())
        .unwrap_or(HeadTargetKind::OrgUnit);
    let head_role = HeadRole::parse(row.try_get::<String, _>("head_role")?.as_str())
        .unwrap_or(HeadRole::Primary);
    let valid_from: Date = row.try_get("valid_from")?;
    let valid_to: Option<Date> = row.try_get("valid_to")?;
    let superseded_on: Option<Date> = row.try_get("superseded_on")?;
    Ok(OrgUnitHeadAppointment {
        id: row.try_get("id")?,
        target_kind,
        target_id: row.try_get("target_id")?,
        employee_id: row.try_get("employee_id")?,
        employee_name: row.try_get("employee_name")?,
        head_role,
        valid_from,
        valid_to,
        acting_for_appointment_id: row.try_get("acting_for_appointment_id")?,
        superseded_by: row.try_get("superseded_by")?,
        note: row.try_get("note")?,
        created_by: row.try_get("created_by")?,
        active: is_active_on(valid_from, valid_to, superseded_on, as_of),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    fn d(y: i32, m: u8, day: u8) -> Date {
        Date::from_calendar_date(y, Month::try_from(m).unwrap(), day).unwrap()
    }

    #[test]
    fn acting_head_requires_end_date_and_rejects_reversed_window() {
        let missing_end = validate_appointment(
            HeadRole::Acting,
            Some("2026-07-01"),
            None,
            None,
            None,
            d(2026, 7, 1),
        )
        .unwrap_err();
        assert_eq!(missing_end.fields[0].code, "acting_head_requires_end_date");

        let reversed = validate_appointment(
            HeadRole::Acting,
            Some("2026-07-10"),
            Some("2026-07-05"),
            None,
            None,
            d(2026, 7, 1),
        )
        .unwrap_err();
        assert_eq!(reversed.fields[0].code, "valid_to_before_valid_from");
    }

    #[test]
    fn active_as_of_filtering_covers_primary_co_head_and_acting_windows() {
        let primary = (HeadRole::Primary, d(2026, 1, 1), None, None);
        let co_head = (HeadRole::CoHead, d(2026, 2, 1), Some(d(2026, 8, 31)), None);
        let acting = (HeadRole::Acting, d(2026, 3, 1), Some(d(2026, 3, 15)), None);
        let all = [primary, co_head, acting];

        let active_on = |date: Date| -> Vec<HeadRole> {
            let mut roles: Vec<HeadRole> = all
                .iter()
                .filter(|(_, from, to, sup)| is_active_on(*from, *to, *sup, date))
                .map(|(role, _, _, _)| *role)
                .collect();
            roles.sort_by_key(|r| r.priority());
            roles
        };

        assert_eq!(active_on(d(2026, 1, 15)), vec![HeadRole::Primary]);
        assert_eq!(
            active_on(d(2026, 2, 15)),
            vec![HeadRole::Primary, HeadRole::CoHead]
        );
        assert_eq!(
            active_on(d(2026, 3, 10)),
            vec![HeadRole::Primary, HeadRole::CoHead, HeadRole::Acting]
        );
        assert_eq!(
            active_on(d(2026, 4, 1)),
            vec![HeadRole::Primary, HeadRole::CoHead]
        );
        assert_eq!(active_on(d(2026, 9, 1)), vec![HeadRole::Primary]);
    }
}
