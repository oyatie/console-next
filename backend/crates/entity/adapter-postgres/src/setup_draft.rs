// SPDX-License-Identifier: LicenseRef-Proprietary
//! Legal entities and workplaces made from a name alone while the tenant sets up (a roster
//! import names them). Each is a draft: `needs_confirmation`, its first record written in
//! the migration shape the schema relaxes for drafts, so the go-live checklist, not the
//! creation, asks for the registration and other details. A workplace gets its own unit in
//! the org tree, as any workplace does, so departments and people can be placed there.
//! Undone by voiding, as a mistaken setup record is.

use console_entity_application::Actor;
use console_kernel_core::{AuditEvent, TenantPhase, WriteClass};
use serde_json::json;
use uuid::Uuid;

use crate::org_units::OrgUnitSetupWritePort;
use crate::{Admitted, PgEntityError, Tx, admit, audit, today_kst};

/// A draft to create under a chosen id. `opened_on`: a workplace's opening date, as a person
/// typed it. `opened`: the day its first record starts when none was (today when `None`).
#[derive(Debug, Clone)]
pub struct Draft {
    pub id: Uuid,
    pub name: String,
    pub opened: Option<time::Date>,
    pub opened_on: Option<time::Date>,
}

/// The setup admission, or `phase_not_setup`: after go-live a legal entity or workplace is
/// registered with its details, never drafted from a name.
async fn admit_setup(tx: &mut Tx<'_>) -> Result<Admitted, PgEntityError> {
    let admitted = admit(tx, WriteClass::EntityStructure).await?;
    if admitted.phase != TenantPhase::Setup {
        return Err(console_entity_domain::Refusal::conflict(
            console_kernel_core::tenant_phase::PHASE_NOT_SETUP,
            "a legal entity or workplace is drafted from a name only during setup",
        )
        .into());
    }
    Ok(admitted)
}

/// The first record's shared columns: change mode, reason, actor, digest and snapshot.
fn first_record(admitted: Admitted, name: &str) -> (String, serde_json::Value, serde_json::Value) {
    let reason: console_entity_domain::RevisionReason =
        console_entity_domain::SystemReason::Create.into();
    (
        reason.as_str().to_owned(),
        json!({ "name": name, "draft": true }),
        admitted.snapshot(),
    )
}

/// Draft legal entities, then workplaces (`(legal entity, draft)`) under them or under
/// legal entities on file, inside the caller's transaction. The first workplace of a legal
/// entity with none becomes its primary.
///
/// # Errors
/// `phase_not_setup`, the canonical org-unit owner's refusal, or a database fault.
pub async fn create_drafts_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    (entities, workplaces): (&[Draft], &[(Uuid, Draft)]),
    port: &dyn OrgUnitSetupWritePort,
) -> Result<Vec<AuditEvent>, PgEntityError> {
    let admitted = admit_setup(tx).await?;
    let today = today_kst(tx).await?;
    let mut events = Vec::new();
    for draft in entities {
        let (reason, payload, snapshot) = first_record(admitted, &draft.name);
        sqlx::query(
            "INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode, created_by) \
             VALUES (NULLIF(current_setting('app.current_org', true), '')::uuid, $1, true, $2, $3)",
        )
        .bind(draft.id)
        .bind(admitted.mode.as_str())
        .bind(*actor.user.as_uuid())
        .execute(tx.as_mut())
        .await?;
        sqlx::query(
            "INSERT INTO legal_entity_revisions (org_id, legal_entity_id, version, command_id, effective_from, name, \
               change_mode, reason_code, actor_id, payload_digest, settings_snapshot) \
             VALUES (NULLIF(current_setting('app.current_org', true), '')::uuid, $1, 1, $2, $3, $4, 'MIGRATION', $5, $6, \
               sha256(convert_to($7::jsonb::text, 'UTF8')), $8)",
        )
        .bind(draft.id)
        .bind(Uuid::new_v4())
        .bind(draft.opened.unwrap_or(today).min(today))
        .bind(&draft.name)
        .bind(&reason)
        .bind(*actor.user.as_uuid())
        .bind(&payload)
        .bind(&snapshot)
        .execute(tx.as_mut())
        .await?;
        events.push(audit(
            actor,
            "legal_entity.create",
            "legal_entity",
            draft.id,
            admitted,
            json!({ "name": draft.name, "needs_confirmation": true }),
        )?);
    }
    for (entity, draft) in workplaces {
        let (reason, payload, snapshot) = first_record(admitted, &draft.name);
        // The branch behind it, as the org screens give a workplace: go-live then needs nothing more.
        let label: String = sqlx::query_scalar(
            "SELECT name FROM legal_entity_revisions WHERE legal_entity_id = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(entity)
        .fetch_one(tx.as_mut())
        .await?;
        let branch =
            crate::workplace_branch::default_branch(tx, *entity, &label, &draft.name, None).await?;
        sqlx::query(
            "INSERT INTO workplaces (org_id, id, legal_entity_id, default_branch_id, needs_confirmation, \
               created_change_mode, created_by) \
             VALUES (NULLIF(current_setting('app.current_org', true), '')::uuid, $1, $2, $5, true, $3, $4)",
        )
        .bind(draft.id)
        .bind(entity)
        .bind(admitted.mode.as_str())
        .bind(*actor.user.as_uuid())
        .bind(branch)
        .execute(tx.as_mut())
        .await?;
        sqlx::query(
            "INSERT INTO workplace_revisions (org_id, workplace_id, version, command_id, effective_from, name, status, \
               change_mode, reason_code, actor_id, payload_digest, settings_snapshot, opened_on) \
             VALUES (NULLIF(current_setting('app.current_org', true), '')::uuid, $1, 1, $2, $3, $4, 'CONTINUING', \
               'MIGRATION', $5, $6, sha256(convert_to($7::jsonb::text, 'UTF8')), $8, $9)",
        )
        .bind(draft.id)
        .bind(Uuid::new_v4())
        .bind(draft.opened_on.or(draft.opened).unwrap_or(today).min(today))
        .bind(&draft.name)
        .bind(&reason)
        .bind(*actor.user.as_uuid())
        .bind(&payload)
        .bind(&snapshot)
        .bind(draft.opened_on)
        .execute(tx.as_mut())
        .await?;
        sqlx::query(
            "UPDATE legal_entities SET primary_workplace_id = $2 WHERE id = $1 AND primary_workplace_id IS NULL",
        )
        .bind(entity)
        .bind(draft.id)
        .execute(tx.as_mut())
        .await?;
        let site =
            crate::site_unit::workplace_unit(tx, actor, draft.id, today, admitted, port).await?;
        events.push(audit(
            actor,
            "workplace.create",
            "workplace",
            draft.id,
            admitted,
            json!({ "legal_entity_id": entity, "name": draft.name, "org_unit_id": site, "needs_confirmation": true }),
        )?);
    }
    Ok(events)
}

/// The name a legal entity was drafted under in setup, while nobody has confirmed the record;
/// `None` for one that is confirmed, and for one an upgrade made out of an old company label.
///
/// # Errors
/// A database fault.
pub async fn draft_name(
    tx: &mut Tx<'_>,
    org: Uuid,
    entity: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT r.name FROM legal_entities e \
         JOIN legal_entity_revisions r ON r.org_id = e.org_id AND r.legal_entity_id = e.id \
         WHERE e.org_id = $1 AND e.id = $2 AND e.needs_confirmation AND e.voided_at IS NULL \
           AND e.created_change_mode <> 'MIGRATION' \
         ORDER BY r.version DESC LIMIT 1",
    )
    .bind(org)
    .bind(entity)
    .fetch_optional(tx.as_mut())
    .await
}

/// Void drafted workplaces, then drafted legal entities (with what is left under them),
/// inside the caller's transaction: the undo of [`create_drafts_in_tx`] once nobody is
/// placed there. Refused as any setup void is while people or departments remain.
///
/// # Errors
/// `record_in_use`, the canonical org-unit owner's refusal, or a database fault.
pub async fn void_drafts_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    (entities, workplaces): (&[Uuid], &[Uuid]),
    reason: &str,
    port: &dyn OrgUnitSetupWritePort,
) -> Result<Vec<AuditEvent>, PgEntityError> {
    let mut events = Vec::new();
    for id in workplaces {
        let admitted = crate::record_end::admit_void(tx, "workplace_id", *id).await?;
        events.push(
            crate::workplace_void::void_workplace_in_tx(tx, actor, admitted, *id, reason, port)
                .await?,
        );
    }
    for id in entities {
        let admitted = crate::record_end::admit_void(tx, "legal_entity_id", *id).await?;
        events.push(
            crate::legal_entity_tx::void_entity_in_tx(tx, actor, admitted, *id, reason, port)
                .await?,
        );
    }
    Ok(events)
}
