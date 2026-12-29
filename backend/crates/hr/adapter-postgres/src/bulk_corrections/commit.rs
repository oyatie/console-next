//! Committing a bulk correction: one job, one transaction. The employees are
//! locked in id order and planned again; a plan that no longer matches the
//! preview's digest refuses the whole job (409 `rows_changed_since_preview`,
//! carrying the fresh preview). Then every CHANGE / PENDING row is written
//! through the correction ledger, high-risk fields filed for a second person
//! or applied by the step-up-verified sole holder with the review flag. Without
//! that step-up the other fields are written and these are held, named per row.

use console_hr_domain::corrections::bulk::FieldPath;
use console_hr_domain::requests::ChangeRequestKind;
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind, PasskeyService};
use console_platform_authz::{Feature, Principal};
use console_platform_db::idempotency::{
    IdempotencyClaim, claim_idempotency_key, complete_idempotency_key, validate_idempotency_key,
};
use console_platform_db::with_audits;
use http::StatusCode;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::plan::{CorrectionPlan, PlannedWrites, plan};
use super::read::{CheckedRequest, check_request};
use super::select::resolve;
use super::{BulkCorrectionRequest, BulkCorrectionResult, BulkCorrectionResultRow};
use crate::authz::authorize_hr_org_wide;
use crate::corrections::{
    CorrectionHolders, LedgerMeta, apply_fields_in_tx, in_setup, reason_in_phase, refusal,
};
use crate::idempotency::idempotency_key_reused;
use crate::own_record::own_record_guard_many;
use crate::requests::cedar::sole_holder_cedar;
use crate::requests::create::{NewChangeRequest, insert_change_request_in_tx};
use crate::{HrError, HrService};

const OPERATION: &str = "employee.correction.bulk";

fn audit(
    org: OrgId,
    actor: UserId,
    action: &str,
    kind: &str,
    id: Uuid,
    after: Value,
) -> Result<AuditEvent, HrError> {
    Ok(AuditEvent::new(
        Some(actor),
        AuditAction::new(action).map_err(HrError::from_kernel)?,
        kind,
        id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(None, Some(after)))
}

/// The sole holder's step-up over the whole job: bound to the preview id and
/// digest, so it signs exactly the rows the person saw (decisions #7 case B).
fn binding(preview_id: Uuid, digest: &str) -> MobilePasskeyStepUpBinding {
    let kind = MobileStepUpActionKind::ExceptionDecide;
    MobilePasskeyStepUpBinding {
        action_kind: kind,
        object_id: preview_id,
        reason_key: kind.expected_reason_key().to_owned(),
        replay_attempt: None,
        payload_hash: Some(digest.to_owned()),
    }
}

/// Field names of `writes` taking `path` (or any path but SECOND_PERSON).
fn names(row: &PlannedWrites, now: bool) -> Vec<String> {
    row.writes
        .iter()
        .filter(|(_, path)| (*path == FieldPath::SecondPerson) != now)
        .map(|((field, _), _)| field.clone())
        .collect()
}

impl HrService {
    /// POST `/api/v1/employees/corrections/bulk` (Idempotency-Key required).
    pub async fn commit_bulk_correction(
        &self,
        principal: Principal,
        passkeys: &PasskeyService,
        idempotency_key: Option<String>,
        body: BulkCorrectionRequest,
        holders: impl Into<CorrectionHolders>,
    ) -> Result<Value, HrError> {
        authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage)?;
        let holders = holders.into();
        let key =
            validate_idempotency_key(idempotency_key.as_deref()).map_err(HrError::validation)?;
        let fingerprint = body.fingerprint();
        let CheckedRequest {
            mut targets,
            preview_digest,
            step_up,
            reason,
            note,
        } = check_request(body)?;
        let expected = preview_digest
            .ok_or_else(|| HrError::validation("preview_digest is required; preview first"))?;
        let passkeys = passkeys.clone();
        let (org, actor) = (principal.org_id, principal.user_id);
        let (org_uuid, me) = (*org.as_uuid(), *actor.as_uuid());
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                match claim_idempotency_key(tx, OPERATION, &key, &fingerprint).await? {
                    IdempotencyClaim::Replay(response) => return Ok((response, vec![])),
                    IdempotencyClaim::Mismatch => return Err(idempotency_key_reused()),
                    IdempotencyClaim::Fresh => {}
                }
                let reason = reason_in_phase(&reason, in_setup(tx, org_uuid).await?)?;
                let inputs = resolve(tx, &mut targets).await?;
                let ids: Vec<Uuid> = inputs.rows.iter().map(|input| input.employee_id).collect();
                // Id order: the lock order of the bulk lifecycle path and change sets.
                sqlx::query("SELECT id FROM employees WHERE org_id = $1 AND id = ANY($2) ORDER BY id FOR NO KEY UPDATE")
                    .bind(org_uuid)
                    .bind(&ids)
                    .execute(tx.as_mut())
                    .await?;
                let mut planned =
                    plan(tx, &principal, inputs, &holders, &reason, note.as_deref()).await?;
                let fresh = &planned.preview;
                if fresh.preview_digest != expected {
                    let rows = fresh.rows.iter().map(serde_json::to_value)
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|error| HrError::internal(format!("cannot serialize stale correction preview: {error}")))?;
                    return Err(HrError {
                        errors: None,
                        status: StatusCode::CONFLICT,
                        code: "rows_changed_since_preview",
                        message: "the employees changed since the preview; nothing was written. Preview again".to_owned(),
                        refusals: Some(Box::new(Value::Array(rows))),
                    });
                }
                if fresh.counts.change + fresh.counts.pending == 0 {
                    return Err(HrError::validation("no selected employee changes; nothing to write"));
                }
                let mut assertion = None;
                let mut held = Vec::new();
                if let (true, Some(envelope)) = (fresh.step_up_required, step_up) {
                    assertion = Some(
                        passkeys
                            .verify_and_record_step_up_in_tx(tx, envelope, me, &binding(fresh.preview_id, &expected))
                            .await
                            .map_err(|_| refusal(StatusCode::UNAUTHORIZED, "step_up_failed", "the passkey step-up did not verify"))?,
                    );
                } else if fresh.step_up_required {
                    held = planned.hold_for_step_up();
                    if planned.records.iter().all(|record| record.writes.is_empty()) {
                        return Err(refusal(StatusCode::UNAUTHORIZED, "step_up_required", "a sole holder's correction of these fields needs a passkey step-up"));
                    }
                }
                let sole = assertion.is_some();
                let CorrectionPlan { preview: fresh, records } = planned;
                let written: Vec<Uuid> = fresh.rows.iter().zip(&records)
                    .filter(|(_, record)| !record.writes.is_empty())
                    .map(|(row, _)| row.employee_id)
                    .collect();
                own_record_guard_many(tx, org, actor, &written, Feature::EmployeeDirectoryManage).await?;
                let mut held = held.into_iter();
                let job = fresh.preview_id;
                let mut fields: Vec<String> = records.iter()
                    .flat_map(|record| record.writes.iter().map(|((field, _), _)| field.clone()))
                    .collect();
                fields.sort();
                fields.dedup();
                let c = &fresh.counts;
                let inserted = sqlx::query(
                    "INSERT INTO employee_correction_batches (org_id, id, preview_digest, fields, reason_code, \
                        selected_count, change_count, pending_count, unchanged_count, refused_count, review_required, created_by) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT DO NOTHING",
                )
                .bind(org_uuid).bind(job).bind(&expected).bind(&fields).bind(&reason)
                .bind(i32::try_from(c.selected).unwrap_or(i32::MAX)).bind(i32::try_from(c.change).unwrap_or(i32::MAX))
                .bind(i32::try_from(c.pending).unwrap_or(i32::MAX)).bind(i32::try_from(c.unchanged).unwrap_or(i32::MAX))
                .bind(i32::try_from(c.refused).unwrap_or(i32::MAX)).bind(sole).bind(me)
                .execute(tx.as_mut())
                .await?
                .rows_affected();
                if inserted == 0 {
                    return Err(refusal(StatusCode::CONFLICT, "bulk_correction_committed", "this preview was already committed; preview again"));
                }
                let mut rows = Vec::with_capacity(records.len());
                let mut audits = Vec::new();
                for (row, record) in fresh.rows.into_iter().zip(records) {
                    let mut result = BulkCorrectionResultRow {
                        employee_id: row.employee_id,
                        outcome: row.outcome,
                        applied: names(&record, true),
                        held: held.next().unwrap_or_default(),
                        pending_request_id: None,
                        code: row.code,
                    };
                    let Some(head) = record.head.as_ref().filter(|_| !record.writes.is_empty()) else {
                        rows.push(result);
                        continue;
                    };
                    let mut review = false;
                    for ((field, _), path) in &record.writes {
                        if *path == FieldPath::SoleHolderReview {
                            sole_holder_cedar(&principal, row.employee_id, holders.of(field, record.sensitive))?;
                            review = true;
                        }
                    }
                    let now: Vec<_> = record.writes.iter()
                        .filter(|(_, path)| *path != FieldPath::SecondPerson)
                        .map(|&(pair, _)| pair.clone())
                        .collect();
                    if !now.is_empty() {
                        let meta = LedgerMeta {
                            import_run_id: None,
                            reason_code: &reason,
                            note: note.as_deref(),
                            corrected_by: me,
                            change_request_id: None,
                            review_required: review,
                            batch_id: Some(job),
                        };
                        apply_fields_in_tx(tx, org_uuid, row.employee_id, head, &now, &meta).await?;
                    }
                    let later: Map<String, Value> = record.writes.iter()
                        .filter(|(_, path)| *path == FieldPath::SecondPerson)
                        .map(|((field, value), _)| (field.clone(), json!(value)))
                        .collect();
                    if !later.is_empty() {
                        let request = insert_change_request_in_tx(tx, NewChangeRequest {
                            org: org_uuid,
                            kind: ChangeRequestKind::ProfileCorrection,
                            subject_type: "EMPLOYEE",
                            subject_id: row.employee_id,
                            // one request per employee; one batch request kind
                            // (design C18, decided once) when second persons need it.
                            payload: &json!({ "changes": later, "bulk_correction_id": job }),
                            reason_code: &reason,
                            note: note.as_deref(),
                            requested_by: me,
                            assignee_user_id: None,
                        }).await?;
                        result.pending_request_id = Some(request.id);
                    }
                    audits.push(audit(org, actor, "employee.correct", "employee", row.employee_id, json!({
                        "applied": &result.applied,
                        "pending": names(&record, false),
                        "review_required": review,
                        "bulk_correction_id": job,
                        "reason_code": &reason,
                    }))?);
                    rows.push(result);
                }
                // Field names and counts only: the values stay in the ledger rows.
                audits.push(audit(org, actor, "employee.correct.bulk", "employee_correction_batch", job, json!({
                    "fields": &fields,
                    "counts": &fresh.counts,
                    "review_required": sole,
                    "step_up_assertion_id": assertion,
                    "reason_code": &reason,
                }))?);
                let response = serde_json::to_value(BulkCorrectionResult { bulk_correction_id: job, counts: fresh.counts, review_required: sole, rows })
                    .map_err(|_| HrError::internal("response serialization failed"))?;
                complete_idempotency_key(tx, OPERATION, &key, &response).await?;
                Ok((response, audits))
            })
        })
        .await
    }
}
