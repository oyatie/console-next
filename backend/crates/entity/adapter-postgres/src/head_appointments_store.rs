// SPDX-License-Identifier: LicenseRef-Proprietary
//! Store entry points for dated head appointments with RLS, idempotency, and audit recording.

use std::sync::Arc;

use console_entity_application::{
    Actor, AppointHeadRequest, EndHeadRequest, OrgUnitHeadAppointment, OrgUnitHeadAppointmentList,
};
use console_entity_domain::Refusal;
use console_entity_domain::head_appointments::{HeadTargetKind, parse_optional_date};
use console_kernel_core::{OrgId, WriteClass};
use console_platform_db::approval_heads::resolve_workplace_for_org_unit_in_tx;
use console_platform_db::{with_audits, with_org_conn, with_org_snapshot};
use serde_json::json;
use sqlx::Row;
use time::Date;
use uuid::Uuid;

use crate::command::{Outcome, claim, finish};
use crate::head_appointments::{
    appoint_head_in_tx, end_head_in_tx, fetch_appointment_in_tx, list_heads_in_tx,
};
use crate::org_tree;
use crate::org_units::OrgUnitSetupWritePort;
use crate::{PgEntityError, PgEntityStore, admit, audit, today_kst};

impl PgEntityStore {
    /// List active and historical head appointments for an org unit or workplace within the
    /// actor's reach. The note and its author are personal: only for `personal` callers, those
    /// who may manage the record.
    ///
    /// # Errors
    /// `org_unit_not_found`, `workplace_not_found` (also outside the actor's reach), or
    /// database faults.
    pub async fn list_head_appointments(
        &self,
        actor: &Actor,
        target_kind: HeadTargetKind,
        target_id: Uuid,
        as_of: Option<Date>,
        personal: bool,
    ) -> Result<OrgUnitHeadAppointmentList, PgEntityError> {
        let org = actor.org;
        let granted = actor.scope.granted().map(<[Uuid]>::to_vec);
        let mut list = with_org_snapshot(&self.pool, org, move |tx| {
            Box::pin(async move {
                ensure_target_in_reach(tx, org, target_kind, target_id, granted.as_deref()).await?;
                list_heads_in_tx(tx, org, target_kind, target_id, as_of).await
            })
        })
        .await?;
        if !personal {
            for item in &mut list.items {
                item.note = None;
                item.created_by = None;
            }
        }
        Ok(list)
    }

    /// Resolve the `(target_kind, target_id)` of an appointment for target-specific authorization.
    ///
    /// # Errors
    /// `head_appointment_not_found` or database faults.
    pub async fn head_appointment_target(
        &self,
        actor: &Actor,
        appointment_id: Uuid,
    ) -> Result<(HeadTargetKind, Uuid), PgEntityError> {
        let org = actor.org;
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move {
                let row = sqlx::query(
                    "SELECT target_kind, target_id FROM org_unit_head_appointments \
                     WHERE org_id = $1 AND id = $2",
                )
                .bind(*org.as_uuid())
                .bind(appointment_id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| Refusal::not_found("head_appointment_not_found"))?;
                let kind_raw: String = row.try_get("target_kind")?;
                let kind = HeadTargetKind::parse(&kind_raw)
                    .ok_or_else(|| Refusal::not_found("head_appointment_not_found"))?;
                let target_id: Uuid = row.try_get("target_id")?;
                Ok((kind, target_id))
            })
        })
        .await
    }

    /// Appoint a primary, co-head, or dated acting head on an org unit or workplace.
    ///
    /// # Errors
    /// Validation refusals, target errors, `employee_id: head_unavailable`, or database faults.
    pub async fn appoint_head(
        &self,
        actor: &Actor,
        target_kind: HeadTargetKind,
        target_id: Uuid,
        cmd: AppointHeadRequest,
        org_units: Option<Arc<dyn OrgUnitSetupWritePort>>,
    ) -> Result<OrgUnitHeadAppointment, PgEntityError> {
        let actor = actor.clone();
        let (action, target_type) = match target_kind {
            HeadTargetKind::OrgUnit => ("org_unit.head_appoint", "org_unit"),
            HeadTargetKind::Workplace => ("workplace.head_appoint", "workplace"),
        };
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let replayed = claim(
                    tx,
                    &actor,
                    action,
                    json!({
                        "target_kind": target_kind.as_str(),
                        "target_id": target_id,
                        "input": cmd,
                    }),
                )
                .await?;
                let today = today_kst(tx).await?;
                if let Some(done) = replayed {
                    let appt_id = done
                        .target
                        .ok_or_else(|| Refusal::not_found("head_appointment_not_found"))?;
                    let record = fetch_appointment_in_tx(tx, actor.org, appt_id, today).await?;
                    return Ok((record, vec![]));
                }
                let admitted = admit(tx, WriteClass::EntityStructure).await?;
                let record = appoint_head_in_tx(
                    tx,
                    &actor,
                    target_kind,
                    target_id,
                    &cmd,
                    today,
                    org_units.as_deref(),
                )
                .await?;
                let event = audit(
                    &actor,
                    action,
                    target_type,
                    target_id,
                    admitted,
                    json!({
                        "appointment_id": record.id,
                        "employee_id": record.employee_id,
                        "head_role": record.head_role,
                        "valid_from": record.valid_from.to_string(),
                        "valid_to": record.valid_to.map(|d| d.to_string()),
                        "acting_for_appointment_id": record.acting_for_appointment_id,
                    }),
                )?;
                let mode: String = admitted.mode.as_str().into();
                finish(
                    tx,
                    &actor,
                    &Outcome {
                        target: Some(record.id),
                        change_mode: Some(mode),
                        count: None,
                    },
                )
                .await?;
                Ok((record, vec![event]))
            })
        })
        .await
    }

    /// End an existing head appointment on `cmd.valid_to` (or today KST when omitted).
    ///
    /// # Errors
    /// `head_appointment_not_found`, validation refusals, or database faults.
    pub async fn end_head_appointment(
        &self,
        actor: &Actor,
        appointment_id: Uuid,
        cmd: EndHeadRequest,
        org_units: Option<Arc<dyn OrgUnitSetupWritePort>>,
    ) -> Result<OrgUnitHeadAppointment, PgEntityError> {
        let valid_to = parse_optional_date("valid_to", cmd.valid_to.as_deref())?;
        let actor = actor.clone();
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let replayed = claim(
                    tx,
                    &actor,
                    "org_head.end",
                    json!({
                        "appointment_id": appointment_id,
                        "valid_to": cmd.valid_to,
                    }),
                )
                .await?;
                let today = today_kst(tx).await?;
                if replayed.is_some() {
                    let record =
                        fetch_appointment_in_tx(tx, actor.org, appointment_id, today).await?;
                    return Ok((record, vec![]));
                }
                let admitted = admit(tx, WriteClass::EntityStructure).await?;
                let record = end_head_in_tx(
                    tx,
                    actor.org,
                    appointment_id,
                    valid_to,
                    &actor,
                    org_units.as_deref(),
                )
                .await?;
                let (action, target_type) = match record.target_kind {
                    HeadTargetKind::OrgUnit => ("org_unit.head_end", "org_unit"),
                    HeadTargetKind::Workplace => ("workplace.head_end", "workplace"),
                };
                let event = audit(
                    &actor,
                    action,
                    target_type,
                    record.target_id,
                    admitted,
                    json!({
                        "appointment_id": record.id,
                        "employee_id": record.employee_id,
                        "head_role": record.head_role,
                        "valid_to": record.valid_to.map(|d| d.to_string()),
                    }),
                )?;
                let mode: String = admitted.mode.as_str().into();
                finish(
                    tx,
                    &actor,
                    &Outcome {
                        target: Some(record.id),
                        change_mode: Some(mode),
                        count: None,
                    },
                )
                .await?;
                Ok((record, vec![event]))
            })
        })
        .await
    }
}

/// The target exists and is within `granted` (`None`: the whole tenant). A department is
/// reached through the workplace it sits under, as the chart places it; one under no
/// workplace belongs to no legal entity, so only a tenant-wide reach sees it.
pub(crate) async fn ensure_target_in_reach(
    tx: &mut crate::Tx<'_>,
    org: OrgId,
    target_kind: HeadTargetKind,
    target_id: Uuid,
    granted: Option<&[Uuid]>,
) -> Result<(), PgEntityError> {
    let (workplace, missing) = match target_kind {
        HeadTargetKind::OrgUnit => {
            if org_tree::head(tx, target_id).await?.is_none() {
                return Err(Refusal::not_found("org_unit_not_found").into());
            }
            if granted.is_none() {
                return Ok(());
            }
            let workplace =
                resolve_workplace_for_org_unit_in_tx(tx, *org.as_uuid(), target_id).await?;
            (workplace, "org_unit_not_found")
        }
        HeadTargetKind::Workplace => (Some(target_id), "workplace_not_found"),
    };
    let reached: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM workplaces WHERE id = $1 AND voided_at IS NULL \
           AND ($2::uuid[] IS NULL OR id = ANY($2) OR legal_entity_id = ANY($2)))",
    )
    .bind(workplace)
    .bind(granted)
    .fetch_one(tx.as_mut())
    .await?;
    if !reached {
        return Err(Refusal::not_found(missing).into());
    }
    Ok(())
}

/// Whether department `unit` lies inside `granted`, by [`ensure_target_in_reach`]'s rule; a unit
/// that no longer exists lies outside.
pub(crate) async fn unit_reached(
    tx: &mut crate::Tx<'_>,
    org: OrgId,
    unit: Uuid,
    granted: &[Uuid],
) -> Result<bool, PgEntityError> {
    match ensure_target_in_reach(tx, org, HeadTargetKind::OrgUnit, unit, Some(granted)).await {
        Ok(()) => Ok(true),
        Err(PgEntityError::Refused(_)) => Ok(false),
        Err(error) => Err(error),
    }
}
