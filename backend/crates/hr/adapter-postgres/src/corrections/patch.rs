//! `PATCH /employees/{id}`: an HR person corrects master data (correction).
//! Low-risk fields apply at once; a high-risk field goes to a second person
//! through a BW-17 request, or, for a sole holder, applies after a step-up
//! bound to the payload, with the review flag (decisions #7 case B; 401
//! without). In SETUP every field applies at once, as entered.

use console_hr_domain::corrections::{CorrectionRoute, HighRiskPath, route_for_current};
use console_hr_domain::requests::ChangeRequestKind;
use console_kernel_core::{AuditAction, AuditEvent, KernelError, TraceContext, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind, PasskeyService};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use http::StatusCode;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    CheckedChange, CorrectEmployeeRequest, CorrectionHolders, CorrectionOutcome,
    FIRST_RECORD_REASON, FieldValue, LedgerMeta, LockedEmployee, apply_fields_in_tx,
    check_against_record, check_change, in_setup, lock_employee, reason_in_phase, refusal,
};
use crate::authz::{authorize_hr_person, hr_reach};
use crate::digest::sha256_hex;
use crate::own_record::own_record_guard;
use crate::pay_right::{guard_pay_change, is_pay_field, sensitive_among};
use crate::requests::cedar::sole_holder_cedar;
use crate::requests::create::{NewChangeRequest, insert_change_request_in_tx};
use crate::requests::note;
use crate::{HrError, HrService};

fn check_changes(changes: &Map<String, Value>) -> Result<Vec<CheckedChange>, HrError> {
    if changes.is_empty() {
        return Err(HrError::validation("changes must name at least one field"));
    }
    changes
        .iter()
        .map(|(field, value)| check_change(field, value))
        .collect()
}

/// Low-risk and high-risk pairs once the record is known: a field recorded
/// for the first time is low-risk (`route_for_current`).
fn split(checked: Vec<CheckedChange>, head: &LockedEmployee) -> (Vec<FieldValue>, Vec<FieldValue>) {
    let (mut low, mut high) = (Vec::new(), Vec::new());
    for CheckedChange { value: pair, route } in checked {
        let recorded = head.current(&pair.0).is_some();
        match route_for_current(route, recorded) {
            CorrectionRoute::Low => low.push(pair),
            _ => high.push(pair),
        }
    }
    (low, high)
}

/// The canonical payload a sole holder's step-up signs: `changes` as sent,
/// keys sorted, no whitespace. Its SHA-256 hex is the binding's `payload_hash`.
#[must_use]
pub fn correction_payload(changes: &Map<String, Value>) -> String {
    Value::Object(changes.clone()).to_string()
}

/// The step-up binding of a sole holder's correction of `employee_id`. No
/// correction kind exists in the F-CEDAR step-up enum; the sole-holder self
/// decision is the governed exception of decisions #7 case B, so it signs as
/// EXCEPTION_DECIDE, bound to this employee and payload (no cross-use).
// no correction kind in the F-CEDAR step-up enum (one migration,
// F-CEDAR-owned); add CORRECTION_SOLE_HOLDER there when it reopens the enum.
#[must_use]
pub fn correction_binding(
    employee_id: Uuid,
    changes: &Map<String, Value>,
) -> MobilePasskeyStepUpBinding {
    let kind = MobileStepUpActionKind::ExceptionDecide;
    MobilePasskeyStepUpBinding {
        action_kind: kind,
        object_id: employee_id,
        reason_key: kind.expected_reason_key().to_owned(),
        replay_attempt: None,
        payload_hash: Some(sha256_hex(correction_payload(changes).as_bytes())),
    }
}

fn unauthorized(code: &'static str, message: &str) -> HrError {
    refusal(StatusCode::UNAUTHORIZED, code, message)
}

impl HrService {
    pub async fn correct_employee(
        &self,
        principal: Principal,
        passkeys: &PasskeyService,
        employee_id: Uuid,
        body: CorrectEmployeeRequest,
        holders: impl Into<CorrectionHolders>,
    ) -> Result<CorrectionOutcome, HrError> {
        let holders = holders.into();
        hr_reach(&principal, Feature::EmployeeDirectoryManage)?;
        let expected = OffsetDateTime::parse(
            body.expected_updated_at.trim(),
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|_| HrError::validation("expected_updated_at must be an RFC 3339 timestamp"))?;
        let checked = check_changes(&body.changes)?;
        let changes = body.changes;
        let envelope = body.step_up;
        let passkeys = passkeys.clone();
        let raw_reason = body.reason_code;
        let note = note(body.note.as_deref())?;
        let me = *principal.user_id.as_uuid();
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                authorize_hr_person(tx, &principal, Feature::EmployeeDirectoryManage, employee_id).await?;
                let head = lock_employee(tx, org_uuid, employee_id).await?;
                let actor = UserId::from_uuid(me);
                own_record_guard(tx, org, actor, employee_id, Feature::EmployeeDirectoryManage).await?;
                let mut sensitive = None;
                if checked.iter().any(|change| is_pay_field(&change.value.0)) {
                    guard_pay_change(tx, &principal, employee_id).await?;
                    sensitive = sensitive_among(tx, org_uuid, &[employee_id]).await?.remove(&employee_id);
                }
                if head.updated_at != expected {
                    return Err(HrError::from_kernel(KernelError::conflict(
                        "employee changed since it was read; reload before correcting",
                    )));
                }
                let setup = in_setup(tx, org_uuid).await?;
                let first = checked.iter().all(|change| head.current(&change.value.0).is_none());
                let reason = if first && !setup && raw_reason.trim().is_empty() {
                    FIRST_RECORD_REASON.to_owned()
                } else {
                    reason_in_phase(&raw_reason, setup)?
                };
                let (low, high) = if setup {
                    (checked.into_iter().map(|c| c.value).collect(), Vec::new())
                } else {
                    split(checked, &head)
                };
                let (mut alone, mut later) = (Vec::new(), Vec::new());
                for change in high {
                    match holders.of(&change.0, sensitive).path() {
                        Some(HighRiskPath::SoleHolderReview) => alone.push(change),
                        Some(HighRiskPath::SecondPerson) => later.push(change),
                        None => {
                            return Err(refusal(
                                StatusCode::FORBIDDEN,
                                "employee_correction_sole_holder_refused",
                                "no second person can approve this correction and the organization refuses sole-holder corrections",
                            ));
                        }
                    }
                }
                let sole = !alone.is_empty();
                let mut assertion = None;
                if sole {
                    let envelope = envelope.ok_or_else(|| {
                        unauthorized(
                            "step_up_required",
                            "a sole holder's correction of this field needs a passkey step-up",
                        )
                    })?;
                    let binding = correction_binding(employee_id, &changes);
                    let verified = passkeys
                        .verify_and_record_step_up_in_tx(tx, envelope, me, &binding)
                        .await
                        .map_err(|_| {
                            unauthorized("step_up_failed", "the passkey step-up did not verify")
                        })?;
                    for (field, _) in &alone {
                        sole_holder_cedar(&principal, employee_id, holders.of(field, sensitive))?;
                    }
                    // review_required is the only exception-handling mark;
                    // the governed-exception row and after-the-fact review item
                    // land with BW-06/F-EXC (decisions #7 case B).
                    assertion = Some(verified);
                }
                let mut now: Vec<FieldValue> = low;
                let mut pending_request = None;
                now.extend(alone);
                if !later.is_empty() {
                    // Filed only with values the second person can apply.
                    check_against_record(tx, org_uuid, employee_id, &head, &later).await?;
                    let changes: Map<String, Value> =
                        later.iter().map(|(field, value)| (field.clone(), json!(value))).collect();
                    pending_request = Some(
                        insert_change_request_in_tx(
                            tx,
                            NewChangeRequest {
                                org: org_uuid,
                                kind: ChangeRequestKind::ProfileCorrection,
                                subject_type: "EMPLOYEE",
                                subject_id: employee_id,
                                payload: &json!({ "changes": changes }),
                                reason_code: &reason,
                                note: note.as_deref(),
                                requested_by: me,
                                assignee_user_id: None,
                            },
                        )
                        .await?,
                    );
                }
                let updated_at = if now.is_empty() {
                    head.updated_at
                } else {
                    let meta = LedgerMeta {
                        import_run_id: None,
                        reason_code: &reason,
                        note: note.as_deref(),
                        corrected_by: me,
                        change_request_id: None,
                        review_required: sole,
                        batch_id: None,
                    };
                    apply_fields_in_tx(tx, org_uuid, employee_id, &head, &now, &meta).await?
                };
                let (before, after) = super::catalog::audit_snapshots(&head, &now);
                let applied: Vec<String> = now.into_iter().map(|(field, _)| field).collect();
                // Field names only: the values stay in the ledger rows.
                let event = AuditEvent::new(
                    Some(principal.user_id),
                    AuditAction::new("employee.correct").map_err(HrError::from_kernel)?,
                    "employee",
                    employee_id.to_string(),
                    TraceContext::generate(),
                    OffsetDateTime::now_utc(),
                )
                .with_org(org)
                .with_snapshots(
                    before,
                    Some(json!({
                        "classification": after,
                        "applied": &applied,
                        "pending": later.iter().map(|(field, _)| field).collect::<Vec<_>>(),
                        "review_required": sole,
                        "step_up_assertion_id": assertion,
                        "reason_code": &reason,
                    })),
                );
                let outcome = CorrectionOutcome {
                    employee_id,
                    updated_at,
                    applied,
                    review_required: sole,
                    pending_request,
                };
                Ok((outcome, vec![event]))
            })
        })
        .await
    }
}
