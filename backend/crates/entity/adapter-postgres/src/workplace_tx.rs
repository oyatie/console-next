//! Workplace writes inside the caller's transaction: the one-by-one create
//! and revise (`workplace.rs`) and the bulk batch (MR-29) share them.

use console_entity_application::{Actor, CreateWorkplace, WorkplaceRevision};
use console_entity_domain::Refusal;
use console_entity_domain::workplace::{WorkplaceContext, validate_workplace_resolved};
use console_kernel_core::{AuditEvent, TenantPhase};
use serde_json::json;
use uuid::Uuid;

use crate::org_units::OrgUnitSetupWritePort;
use crate::site_unit::{rename_site, workplace_unit};
use crate::workplace::{lock_entity, lock_workplace, registration_facts, set_roles_on_create};
use crate::workplace_branch::default_branch;
use crate::workplace_kind::usable_kind;
use crate::workplace_revision::{insert_insurance, insert_revision};
use crate::{Admitted, PgEntityError, RevisionMeta, Tx, audit, today_kst};

#[path = "workplace_tx/opening.rs"]
mod opening;
#[path = "workplace_tx/registration_answer.rs"]
mod registration;
use registration::resolved_reason;
pub(crate) use registration::{answer_event, observe_answer, registration_answer};

/// Create a workplace under `entity` inside the caller's transaction (the
/// one-by-one create and the bulk batch share it).
pub(crate) async fn create_workplace_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    entity: Uuid,
    cmd: &CreateWorkplace,
    port: &dyn OrgUnitSetupWritePort,
    references: Option<console_entity_application::WorkplaceReferenceResolver>,
) -> Result<(Uuid, Vec<AuditEvent>), PgEntityError> {
    let facts = lock_entity(tx, entity).await?;
    let today = today_kst(tx).await?;
    let (of_other, reg_address) =
        registration_facts(tx, entity, cmd.input.registration_id, None).await?;
    let ctx = WorkplaceContext {
        biz_kind: facts.biz_kind,
        registration_is_unit_taxation_of_other: of_other,
        creating: true,
        draft: false,
    };
    let reason = resolved_reason(&cmd.input, None, references)?;
    // During setup a blank opening date is recorded as not entered (go-live does not ask for it):
    // the workplace is checked as if it had one, and its first record takes the draft shape.
    let unentered =
        admitted.phase == TenantPhase::Setup && opening::blank(cmd.input.opened_on.as_deref());
    let checked = opening::checked(&cmd.input, unentered, today);
    // During setup a workplace is created with what was answered: an address or social insurance
    // answer not given yet is recorded as not entered, the workplace awaits confirmation and its
    // first record takes the draft shape. A value given is checked as always, and after go-live
    // every answer is required.
    let (mut draft, complete) =
        match validate_workplace_resolved(&checked, ctx, today, reason.as_ref()) {
            Ok(draft) => (draft, true),
            Err(_) if admitted.phase == TenantPhase::Setup => {
                let ctx = WorkplaceContext { draft: true, ..ctx };
                let draft = validate_workplace_resolved(&checked, ctx, today, reason.as_ref())?;
                (draft, false)
            }
            Err(refusal) => return Err(refusal.into()),
        };
    if unentered {
        draft.opened_on = None;
    }
    let kind = usable_kind(tx, cmd.kind_code.as_deref(), None).await?;
    let branch =
        default_branch(tx, entity, &facts.name, &draft.name, cmd.default_branch_id).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO workplaces (org_id, legal_entity_id, registration_id, sub_serial, default_branch_id, \
           created_change_mode, created_by, kind_code, not_registered_reason_code, not_registered_reason_label, \
           not_registered_reason_list_key, not_registered_reason_version, is_abstract, needs_confirmation) \
         VALUES (NULLIF(current_setting('app.current_org', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
    )
    .bind(entity)
    .bind(draft.registration_id)
    .bind(draft.sub_serial.as_ref().map(|s| s.as_str().to_owned()))
    .bind(branch)
    .bind(admitted.mode.as_str())
    .bind(*actor.user.as_uuid())
    .bind(&kind)
    .bind(draft.not_registered_reason.as_ref().map(|r| r.code.as_str()))
    .bind(draft.not_registered_reason.as_ref().map(|r| r.label.as_str()))
    .bind(
        draft
            .not_registered_reason
            .as_ref()
            .map(|r| r.list_key.as_str()),
    )
    .bind(draft.not_registered_reason.as_ref().map(|r| r.version.as_str()))
    .bind(draft.is_abstract)
    .bind(!complete)
    .fetch_one(tx.as_mut())
    .await?;
    // INTEG-3: the first record starts at the opening date (today while none was entered).
    let meta = RevisionMeta {
        version: 1,
        effective_from: draft.opened_on.unwrap_or(today),
        reason_code: console_entity_domain::SystemReason::Create.into(),
        admitted,
        actor,
        payload: serde_json::to_value(&draft)?,
    };
    let first = RevisionMeta {
        admitted: admitted.drafted(complete && !unentered),
        payload: meta.payload.clone(),
        reason_code: console_entity_domain::SystemReason::Create.into(),
        ..meta
    };
    insert_revision(tx, id, &draft, reg_address, &first).await?;
    for insurance in &draft.insurance {
        insert_insurance(tx, id, insurance, &meta).await?;
    }
    set_roles_on_create(
        tx,
        entity,
        id,
        cmd.is_primary,
        cmd.is_head_office,
        draft.registration_id,
        of_other,
    )
    .await?;
    // decisions #14.1: its own org-tree unit, so people can be placed here with no department.
    let site = workplace_unit(tx, actor, id, today, admitted, port).await?;
    let event = audit(
        actor,
        "workplace.create",
        "workplace",
        id,
        admitted,
        json!({ "legal_entity_id": entity, "name": draft.name, "default_branch_id": branch, "org_unit_id": site, "kind_code": kind }),
    )?;
    let answer = answer_event(actor, admitted, id, None, draft.registration_answer)?;
    observe_answer(draft.registration_answer);
    Ok((id, vec![event, answer]))
}

/// Append a full-state revision of workplace `id` inside the caller's
/// transaction; returns its legal entity.
pub(crate) async fn revise_workplace_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    id: Uuid,
    rev: WorkplaceRevision,
    port: &dyn OrgUnitSetupWritePort,
    references: Option<console_entity_application::WorkplaceReferenceResolver>,
) -> Result<(Uuid, Vec<AuditEvent>), PgEntityError> {
    let env = crate::revision_envelope(&rev)?;
    let (effective_from, reason) = (env.effective_from, env.reason);
    let (entity, registration, version) = lock_workplace(tx, id).await?;
    let before_reason = registration::stored_reason(tx, id).await?;
    let before_answer = registration_answer(
        registration,
        before_reason.as_ref().map(|r| r.code.as_str()),
    );
    crate::ensure_version(env.expected_version, version)?;
    let facts = lock_entity(tx, entity).await?;
    let today = today_kst(tx).await?;
    let latest: Option<time::Date> = sqlx::query_scalar(
        "SELECT max(effective_from) FROM workplace_revisions WHERE workplace_id = $1",
    )
    .bind(id)
    .fetch_one(tx.as_mut())
    .await?;
    if latest.is_some_and(|d| d > today && effective_from < d) {
        let code = console_entity_domain::reissue::WORKPLACE_CHANGE_SCHEDULED;
        return Err(Refusal::field("effective_from", code).into());
    }
    if rev.input.registration_id.is_some() && rev.input.registration_id != registration {
        return Err(Refusal::field("registration_id", "use_registration_change").into());
    }
    let mut input = rev.input;
    input.registration_id = registration;
    let (of_other, reg_address) = registration_facts(tx, entity, registration, Some(id)).await?;
    let ctx = WorkplaceContext {
        biz_kind: facts.biz_kind,
        registration_is_unit_taxation_of_other: of_other,
        creating: false,
        draft: false,
    };
    let resolved_reason = resolved_reason(&input, before_reason.as_ref(), references)?;
    // A workplace that lacks its address or opening date (a draft, or one that went live without) is
    // revised one fact at a time: what it lacks may stay out and the record keeps the draft shape
    // until both are known. A complete record is never revised back into a draft.
    let (pending, incomplete, opening_missing): (bool, bool, bool) = sqlx::query_as(
        "SELECT w.needs_confirmation, COALESCE(l.incomplete, true), COALESCE(l.opening_missing, false) \
         FROM workplaces w LEFT JOIN LATERAL (SELECT NOT ((r.is_abstract OR r.address_id IS NOT NULL) \
           AND r.opened_on IS NOT NULL) AS incomplete, (r.is_abstract OR r.address_id IS NOT NULL) \
           AND r.opened_on IS NULL AS opening_missing FROM workplace_revisions r WHERE r.workplace_id = w.id \
           ORDER BY r.version DESC LIMIT 1) l ON true WHERE w.id = $1",
    )
    .bind(id)
    .fetch_one(tx.as_mut())
    .await?;
    // A confirmed workplace whose opening date nobody entered is revised without one, in any phase,
    // until a person enters it: it is checked as if it had one and keeps the draft shape.
    let unentered = opening_missing && !pending && opening::blank(input.opened_on.as_deref());
    let drafting = !unentered && incomplete;
    let checked = opening::checked(&input, unentered, today);
    let (mut draft, complete) =
        match validate_workplace_resolved(&checked, ctx, today, resolved_reason.as_ref()) {
            Ok(draft) => (draft, !unentered),
            Err(_) if drafting => {
                let ctx = WorkplaceContext { draft: true, ..ctx };
                let draft =
                    validate_workplace_resolved(&input, ctx, today, resolved_reason.as_ref())?;
                (draft, false)
            }
            Err(refusal) => return Err(refusal.into()),
        };
    if unentered {
        draft.opened_on = None;
    }
    // MR-18: the sub-workplace serial number moves with its registration link, as a dated change.
    let serial: Option<String> =
        sqlx::query_scalar("SELECT sub_serial FROM workplaces WHERE id = $1")
            .bind(id)
            .fetch_one(tx.as_mut())
            .await?;
    if draft.sub_serial.as_ref().map(|s| s.as_str()) != serial.as_deref() {
        return Err(Refusal::field("sub_serial", "use_registration_change").into());
    }
    let meta = RevisionMeta {
        version: version + 1,
        effective_from,
        reason_code: reason.clone().into(),
        admitted: admitted.drafted(complete),
        actor,
        payload: serde_json::to_value(&draft)?,
    };
    insert_revision(tx, id, &draft, reg_address, &meta).await?;
    if effective_from <= today {
        rename_site(tx, actor, id, &draft.name, today, port).await?;
    }
    // MR-14: business closure closes the workplace (once it is empty); another status reopens it.
    crate::closure::apply_workplace_status(
        tx,
        actor,
        id,
        entity,
        draft.status,
        draft.status_since,
        today,
        admitted,
        port,
    )
    .await?;
    // A workplace the import drafted before it gave each one a branch takes it with its first full edit.
    let branchless: bool =
        sqlx::query_scalar("SELECT default_branch_id IS NULL FROM workplaces WHERE id = $1")
            .bind(id)
            .fetch_one(tx.as_mut())
            .await?;
    let branch = match branchless {
        true => Some(default_branch(tx, entity, &facts.name, &draft.name, None).await?),
        false => None,
    };
    sqlx::query(
        "UPDATE workplaces SET needs_confirmation = $8, default_branch_id = COALESCE(default_branch_id, $7), \
           not_registered_reason_code = $2, not_registered_reason_label = $3, \
           not_registered_reason_list_key = $4, not_registered_reason_version = $5, is_abstract = $6 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(
        draft
            .not_registered_reason
            .as_ref()
            .map(|r| r.code.as_str()),
    )
    .bind(
        draft
            .not_registered_reason
            .as_ref()
            .map(|r| r.label.as_str()),
    )
    .bind(
        draft
            .not_registered_reason
            .as_ref()
            .map(|r| r.list_key.as_str()),
    )
    .bind(
        draft
            .not_registered_reason
            .as_ref()
            .map(|r| r.version.as_str()),
    )
    .bind(draft.is_abstract)
    .bind(branch)
    // What go-live confirmed waits for no confirmation again.
    .bind(!complete && !unentered && (pending || admitted.phase == TenantPhase::Setup))
    .execute(tx.as_mut())
    .await?;
    let event = audit(
        actor,
        "workplace.revise",
        "workplace",
        id,
        admitted,
        json!({ "version": version + 1, "effective_from": effective_from.to_string(), "reason_code": reason }),
    )?;
    let event = crate::history::seal_changed_fields(
        tx,
        event,
        crate::history::Record::Workplace,
        version + 1,
    )
    .await?;
    let mut events = vec![event];
    if before_answer != draft.registration_answer {
        events.push(answer_event(
            actor,
            admitted,
            id,
            Some(before_answer),
            draft.registration_answer,
        )?);
        observe_answer(draft.registration_answer);
    }
    Ok((entity, events))
}
