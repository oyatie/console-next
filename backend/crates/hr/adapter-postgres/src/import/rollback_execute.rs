// SPDX-License-Identifier: LicenseRef-Proprietary
//! One transaction: reverse effects, preserve provenance, append audits and mark the batch.

use console_entity_adapter_postgres::employment_hire::withdraw_in_tx;
use console_hr_domain::import::plan::PLACE_FIELDS;
use console_hr_domain::import::rollback::InverseRow;
use console_kernel_core::AuditEvent;
use console_ontology_canonical_adapter_postgres::employee_void::VoidMark;
use console_ontology_canonical_adapter_postgres::employment::write_place_heads_in_tx;
use console_platform_authz::Principal;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{Loaded, RollbackOutcome, check_digest, enforce, event, job, plan};
use crate::authz::authorize_hr_org_wide;
use crate::own_record::record_break_glass;
use crate::requests::ChangeRequestResponse;
use crate::{
    HrError,
    corrections::{LedgerMeta, SecondPersonContext, apply_fields_in_tx},
};
use console_platform_authz::Feature;
use console_platform_authz::cedar_pbac::actions::import_rollback::RollbackFacts;

#[allow(clippy::too_many_arguments)]
pub(super) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    run: Uuid,
    loaded: &Loaded,
    reason: &str,
    note: Option<&str>,
    requested_by: Option<Uuid>,
    review: bool,
    org_units: Option<&dyn console_entity_adapter_postgres::OrgUnitSetupWritePort>,
) -> Result<(RollbackOutcome, Vec<AuditEvent>), HrError> {
    let org = *principal.org_id.as_uuid();
    let actor = *principal.user_id.as_uuid();
    let p = &loaded.preview;
    let mut audits = Vec::new();
    if p.mode == "SETUP" {
        // Before go-live later work goes back with the run: a probation it dated reads open again.
        let dated = |r: &&InverseRow| r.fields.iter().any(|f| f.field == "probation_end_date");
        let dated: Vec<Uuid> = (p.rows.iter().filter(dated).map(|r| r.employee_id)).collect();
        sqlx::query(
            "UPDATE employee_employment_profiles SET probation_confirmed_at=NULL, probation_confirmed_by=NULL \
             WHERE org_id=$1 AND employee_id=ANY($2) AND probation_confirmed_at IS NOT NULL",
        )
        .bind(org)
        .bind(&dated)
        .execute(tx.as_mut())
        .await?;
    }
    let left: Vec<Uuid> = p.own_rows.iter().map(|r| r.employee_id).collect();
    for (who, employee) in &loaded.flagged {
        let feature = Feature::EmployeeDirectoryManage;
        record_break_glass(tx, principal.org_id, *who, *employee, feature, Some(run)).await?;
    }
    for row in p.rows.iter().filter(|r| !r.inserted) {
        let fields: Vec<_> = row
            .fields
            .iter()
            .filter(|f| f.field != "home_branch_id" && !PLACE_FIELDS.contains(&f.field.as_str()))
            .map(|f| (f.field.clone(), f.before.clone()))
            .collect();
        if fields.is_empty() {
            continue;
        }
        let head = loaded
            .heads
            .get(&row.employee_id)
            .ok_or_else(|| HrError::internal("locked import head missing"))?;
        let meta = LedgerMeta {
            import_run_id: Some(run),
            reason_code: "IMPORT_ROLLBACK",
            note,
            corrected_by: actor,
            change_request_id: None,
            review_required: review,
            batch_id: None,
        };
        apply_fields_in_tx(tx, org, row.employee_id, head, &fields, &meta).await?;
    }
    // The first place the run gave someone on file goes, with the head that shows it.
    let unplaced: Vec<Uuid> = loaded.unplaced.iter().map(|h| h.employee_id).collect();
    withdraw_in_tx(tx.as_mut(), org, &unplaced)
        .await
        .map_err(crate::lifecycle::title_reason::coded)?;
    write_place_heads_in_tx(tx, org, &loaded.unplaced).await?;
    // A setup leave is immutable: append its rescission instead of deleting history.
    sqlx::query("INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,from_status,to_status,effective_date, \
        comment,reason_code,signoffs,created_by,voids_event_id) \
        SELECT l.org_id,l.employee_id,'RESCIND',l.to_status,COALESCE(l.from_status,'PRE_HIRE'),l.effective_date,NULL,'IMPORT_ROLLBACK','{}'::JSONB,$3,l.id \
        FROM import_run_effects f JOIN employee_lifecycle_events l ON l.org_id=f.org_id AND l.id=f.target_id \
        WHERE f.org_id=$1 AND f.run_id=$2 AND f.effect IN ('setup_leave','onboard_scheduled') AND l.state='APPLIED' \
          AND f.employee_id <> ALL($4)")
        .bind(org).bind(run).bind(actor).bind(&left).execute(tx.as_mut()).await?;
    // Drop only actual run additions. Ledger, snapshots, source rows and audits remain append-only.
    console_ontology_canonical_adapter_postgres::employee_void::close_import_employments_in_tx(
        tx, org, run, &left,
    )
    .await?;
    for row in p.rows.iter().filter(|r| r.inserted) {
        let mark = VoidMark {
            voided_by: actor,
            reason_code: reason,
            mode: p.mode,
        };
        crate::registration_void::void_in_tx(
            tx,
            org,
            row.employee_id,
            &mark,
            (p.mode == "SETUP").then_some(false),
        )
        .await?;
        audits.push(crate::registration_void::void_event(principal,"employee.void",row.employee_id,
            json!({"employee_number":row.employee_number,"mode":p.mode,"import_run_id":run,"reason_code":reason}))?);
    }
    // What the apply created for the organisation goes once nobody is placed there.
    let who = (principal.org_id, principal.user_id, run);
    audits.extend(super::super::setup_create::remove_setup_org(tx, who, org_units).await?);
    // A wrong mapping is not offered again as remembered when the same file comes back.
    crate::import::memory::forget_run(tx, org, run).await?;
    // Nothing the run staged outlives its rollback.
    crate::import::staged_facts::drop_staged(tx, org, Some(run), 0).await?;
    let audit = event(
        principal,
        run,
        "data_import.rollback",
        json!({"inserted":p.rows.iter().filter(|r|r.inserted).count(),
        "updated":p.rows.iter().filter(|r|!r.inserted).count(),"left_own":left,"mode":p.mode,"requester":requested_by,
        "decider":actor,"reason_code":reason,"digest":p.preview_digest,"review_required":review}),
    )?;
    let trace = console_kernel_core::TraceContext::generate();
    let at = sqlx::query_scalar(
        "SELECT import_api.mark_employee_import_rolled_back($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(org)
    .bind(run)
    .bind(actor)
    .bind(requested_by)
    .bind(reason)
    .bind(note)
    .bind(audit.id.as_uuid())
    .bind(trace.trace_id())
    .bind(trace.span_id())
    .fetch_one(tx.as_mut())
    .await?;
    let updated_employee_ids: Vec<Uuid> = p
        .rows
        .iter()
        .filter(|r| !r.inserted)
        .map(|r| r.employee_id)
        .collect();
    console_ontology_canonical_adapter_postgres::id_registered::revert_import_id_type_in_tx(
        tx,
        org,
        run,
        &updated_employee_ids,
    )
    .await
    .map_err(|e| HrError::internal(e.to_string()))?;
    sqlx::query("SELECT set_config('app.import_undo_left', $1::UUID[]::TEXT, true)")
        .bind(&left)
        .execute(tx.as_mut())
        .await?;
    sqlx::query("SELECT import_api.remove_employee_import_effects($1,$2)")
        .bind(org)
        .bind(run)
        .execute(tx.as_mut())
        .await?;
    audits.push(audit);
    Ok((
        RollbackOutcome {
            run_id: run,
            status: "ROLLED_BACK".into(),
            request_id: None,
            review_required: review,
            rolled_back_at: Some(at),
        },
        audits,
    ))
}

/// Closing a pending request changes the derived run status and must reach open result screens.
pub(crate) fn request_closed_event(
    principal: &Principal,
    request: &crate::requests::ChangeRequestResponse,
) -> Result<AuditEvent, HrError> {
    event(
        principal,
        request.subject_id,
        "data_import.rollback_request_closed",
        json!({"request_id":request.id,"status":request.status,"requester":request.requested_by,
            "actor":principal.user_id,"reason_code":request.decision_reason_code,"digest":request.payload["preview_digest"]}),
    )
}

pub async fn apply_requested_rollback_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    request: &ChangeRequestResponse,
    (holders, org_units): (
        SecondPersonContext,
        Option<&dyn console_entity_adapter_postgres::OrgUnitSetupWritePort>,
    ),
) -> Result<Vec<AuditEvent>, HrError> {
    let start = std::time::Instant::now();
    authorize_hr_org_wide(principal, Feature::EmployeeDirectoryManage)?;
    enforce(
        principal,
        RollbackFacts {
            actor_holds_permission: true,
            setup: false,
            routed: true,
            other_eligible_holders: i64::try_from(holders.other_eligible_holders)
                .unwrap_or(i64::MAX),
            sole_holder_refuse: holders.sole_holder_refuse,
            step_up: false,
            filing: false,
            actor_is_requester: request.requested_by == *principal.user_id.as_uuid(),
        },
    )?;
    let digest = request.payload["preview_digest"]
        .as_str()
        .ok_or_else(|| HrError::validation("preview_digest required"))?;
    let loaded = plan::load(
        tx,
        principal,
        request.subject_id,
        (
            Some((request.id, request.created_at)),
            Some(request.requested_by),
        ),
        true,
    )
    .await?;
    check_digest(&loaded.preview, digest)?;
    if loaded.preview.rows.len() > crate::import::apply_job::SETTLE_CHUNK_ROWS {
        let (_, audits) = job::enqueue(
            tx,
            principal,
            request.subject_id,
            &loaded,
            &request.reason_code,
            request.note.as_deref(),
            Some((request.requested_by, request.created_at)),
            false,
        )
        .await?;
        return Ok(audits);
    }
    let (_, audits) = apply(
        tx,
        principal,
        request.subject_id,
        &loaded,
        &request.reason_code,
        request.note.as_deref(),
        Some(request.requested_by),
        false,
        org_units,
    )
    .await?;
    crate::metrics::record_import_rollback("rollback", start.elapsed().as_secs_f64());
    Ok(audits)
}
