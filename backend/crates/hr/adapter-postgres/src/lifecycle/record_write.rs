// SPDX-License-Identifier: LicenseRef-Proprietary
//! The prepared-event write, shared by individual and batch response readers.
use super::{
    hooks::LifecycleTrailHooks, insert::insert_lifecycle_rows, prepare::PreparedLifecycleEvent,
    record::apply_lifecycle_head,
};
use crate::{HrError, cases::open::event_with_register, own_record::own_record_guard};
use console_entity_adapter_postgres::{
    employment_moves::MoveTarget,
    employment_moves_many::{Move, move_many_in_tx},
};
use console_kernel_core::{
    AuditAction, AuditClassification, AuditEvent, ChangeMode, OrgId, TraceContext, UserId,
};
use console_platform_authz::Feature::EmployeeDirectoryManage;
use serde_json::json;
use sqlx::Postgres;
use time::OffsetDateTime;
use uuid::Uuid;

/// The kinds whose effect on many is the head and the placement: [`apply_together_in_tx`] takes them.
pub(super) fn applies_together(event_type: &str) -> bool {
    matches!(event_type, "APPOINT" | "TRANSFER")
}

/// The hooks wrap one head write and one placement write for all applied records, which are of one
/// day. Returns the people who cannot move, each with the refusal; the caller rolls back.
pub(super) async fn apply_together_in_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor): (Uuid, Uuid),
    records: &[(Uuid, Uuid, &PreparedLifecycleEvent)],
    hooks: &LifecycleTrailHooks<'_>,
) -> Result<Vec<(Uuid, HrError)>, HrError> {
    use console_hr_application::lifecycle::hooks::LifecycleApplyHooks;
    let mut moves = Vec::new();
    let mut day = None;
    let mut heads = Vec::new();
    let mut events = Vec::new();
    for (id, employee, prepared) in records {
        if prepared.scheduled {
            continue;
        }
        if prepared.transition.classify.to_worksite_name.is_some() {
            return Err(HrError::internal(
                "a recorded place of work is written for one person at a time",
            ));
        }
        let event = super::hooks::apply_event(
            org,
            *id,
            *employee,
            &prepared.transition.event_type,
            &prepared.transition.effective_date,
        )?;
        hooks
            .before_apply(tx, &event)
            .await
            .map_err(super::title_reason::coded)?;
        heads.push((
            *employee,
            super::record::appointment_head(&prepared.transition, &prepared.target)?,
        ));
        if let Some(to) = prepared.target.workplace {
            day = Some(event.effective_date);
            moves.push(Move {
                employee_id: *employee,
                command_id: *id,
                to: MoveTarget {
                    legal_entity_id: to.legal_entity_id,
                    workplace_id: to.workplace_id,
                    group_transfer_id: None,
                },
            });
        }
        events.push(event);
    }
    console_ontology_canonical_adapter_postgres::employment::apply_appointment_heads_in_tx(
        tx, org, &heads,
    )
    .await?;
    let refused = match day {
        Some(day) => move_many_in_tx(tx.as_mut(), (org, actor), day, &moves).await,
        None => Ok(Vec::new()),
    }
    .map_err(super::title_reason::coded)?;
    for event in events {
        hooks
            .after_apply(tx, &event)
            .await
            .map_err(super::title_reason::coded)?;
    }
    Ok(refused
        .into_iter()
        .map(|(employee, refusal)| (employee, super::title_reason::coded(refusal)))
        .collect())
}

/// A bulk action shares its loaded register through the caller's hooks.
pub(super) async fn record_in_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    employee_id: Uuid,
    prepared: &PreparedLifecycleEvent,
    batch_id: Option<Uuid>,
    hooks: &LifecycleTrailHooks<'_>,
) -> Result<(Uuid, AuditEvent), HrError> {
    own_record_guard(tx, org, actor, employee_id, EmployeeDirectoryManage).await?;
    let (id, audit) = prepare_record_in_tx(tx, org, actor, employee_id, prepared, batch_id).await?;
    insert_lifecycle_rows(
        tx,
        (*org.as_uuid(), *actor.as_uuid(), batch_id),
        &[(id, employee_id, prepared)],
    )
    .await?;
    apply_record_in_tx(
        tx,
        (*org.as_uuid(), id, *actor.as_uuid(), employee_id),
        prepared,
        hooks,
    )
    .await?;
    Ok((id, audit))
}

/// Constructs the audit after the caller's individual or batch self-record guard.
pub(super) async fn prepare_record_in_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    employee_id: Uuid,
    prepared: &PreparedLifecycleEvent,
    batch_id: Option<Uuid>,
) -> Result<(Uuid, AuditEvent), HrError> {
    let org_uuid = *org.as_uuid();
    let PreparedLifecycleEvent {
        transition,
        scheduled,
        replaces,
        replace_reason_code,
        change_mode,
        ..
    } = prepared;
    let scheduled = *scheduled;
    let lifecycle_id = Uuid::new_v4();
    // The replaced event is the one preparation chose: never an exit case's.
    let superseded: Option<Uuid> = match replaces {
        Some(replaced) => {
            sqlx::query_scalar(
                "UPDATE employee_lifecycle_events \
                 SET state = 'CANCELLED', cancelled_by = $3, cancelled_at = now(), superseded_by = $4, \
                     cancel_reason_code = $5 \
                 WHERE org_id = $1 AND id = $2 AND state = 'SCHEDULED' \
                 RETURNING id",
            )
            .bind(org_uuid)
            .bind(replaced)
            .bind(*actor.as_uuid())
            .bind(lifecycle_id)
            .bind(replace_reason_code.as_deref())
            .fetch_optional(tx.as_mut())
            .await?
        }
        None => None,
    };
    if let Some(replaced) = superseded {
        crate::cases::open::cancel(tx, org_uuid, replaced, "SCHEDULE_REPLACED").await?;
    }
    let event = AuditEvent::new(
        Some(actor),
        AuditAction::new(if scheduled {
            "employee.lifecycle.schedule"
        } else {
            "employee.lifecycle.record"
        })
        .map_err(HrError::from_kernel)?,
        "employee",
        employee_id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(
        None,
        Some(json!({
            "lifecycle_event_id": lifecycle_id,
            "employee_id": employee_id,
            "event_type": &transition.event_type,
            "to_status": &transition.to_status,
            "effective_date": &transition.effective_date,
            "state": if scheduled { "SCHEDULED" } else { "APPLIED" },
            "superseded_lifecycle_event_id": superseded,
            "batch_id": batch_id,
            "has_privacy_notice_ack": transition.signoffs.privacy_notice_ack,
            "has_korean_labor_law_ack": transition.signoffs.korean_labor_law_ack,
            "has_payroll_cutoff_ack": transition.signoffs.payroll_cutoff_ack,
            "has_retirement_settlement_ack": transition.signoffs.retirement_settlement_ack,
            "change_mode": change_mode.map(ChangeMode::as_str),
        })),
    )
    // The go-live preview includes leave and transfer records entered during setup.
    .with_classification(AuditClassification {
        badges: (*change_mode == Some(ChangeMode::Setup)).then(|| vec!["setup".to_owned()]),
        anomaly: None,
        reason: None,
    });
    Ok((lifecycle_id, event))
}

pub(super) async fn apply_record_in_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org_uuid, lifecycle_id, actor, employee_id): (Uuid, Uuid, Uuid, Uuid),
    prepared: &PreparedLifecycleEvent,
    hooks: &LifecycleTrailHooks<'_>,
) -> Result<(), HrError> {
    let PreparedLifecycleEvent {
        transition,
        target,
        scheduled,
        ..
    } = prepared;
    if *scheduled && !hooks.defer_cases {
        let register = hooks.register;
        event_with_register(tx, org_uuid, lifecycle_id, register).await?;
    } else if !*scheduled {
        apply_lifecycle_head(
            tx,
            hooks,
            org_uuid,
            lifecycle_id,
            actor,
            employee_id,
            transition,
            target,
        )
        .await?;
    }

    Ok(())
}
