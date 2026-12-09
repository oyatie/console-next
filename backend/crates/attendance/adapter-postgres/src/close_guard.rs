// SPDX-License-Identifier: LicenseRef-Proprietary
//! Preventive 2nd-person month-close gate and bound passkey step-up enforcement.

use console_attendance_application::{
    CloseAttestationRead, CloseCheckRead, CloseStepUpBindingRead,
};
use console_platform_auth::{
    AuthError, MobilePasskeyStepUpEnvelope, MobilePasskeyStepUpVerificationError, PasskeyService,
};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::AttendanceStoreError;

#[path = "close_attestation.rs"]
pub(crate) mod attestation;
#[path = "close_digest.rs"]
pub(crate) mod digest;
#[path = "close_holders.rs"]
pub(crate) mod holders;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CloseGuardPreflight {
    pub self_prepared: bool,
    pub other_close_holders: i64,
    pub second_person_required: bool,
    pub sole_holder_step_up_required: bool,
    pub state_digest: String,
    pub second_person_attestation: Option<CloseAttestationRead>,
    pub step_up_binding: Option<CloseStepUpBindingRead>,
}

impl CloseGuardPreflight {
    #[must_use]
    pub(crate) fn check_read(&self) -> CloseCheckRead {
        if !self.self_prepared {
            CloseCheckRead {
                key: "second_person_attestation".into(),
                ok: true,
                warn: None,
                note: Some("independent_reviewer".into()),
            }
        } else if self.other_close_holders > 0 {
            if self.second_person_attestation.is_some() {
                CloseCheckRead {
                    key: "second_person_attestation".into(),
                    ok: true,
                    warn: None,
                    note: Some("second_person_attested".into()),
                }
            } else {
                CloseCheckRead {
                    key: "second_person_attestation".into(),
                    ok: false,
                    warn: Some(false),
                    note: Some("second_person_required".into()),
                }
            }
        } else {
            CloseCheckRead {
                key: "second_person_attestation".into(),
                ok: true,
                warn: Some(true),
                note: Some("sole_holder_step_up_required".into()),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CloseGuardResolution {
    pub mode: &'static str,
    pub second_attester_user_id: Option<Uuid>,
    pub second_attestation_id: Option<Uuid>,
    pub step_up_receipt_id: Option<Uuid>,
}

pub(crate) async fn actor_prepared_count(
    tx: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    month: Date,
    next_month: Date,
    branch_scope: Option<Uuid>,
) -> Result<i64, AttendanceStoreError> {
    let total: i64 = sqlx::query_scalar(
        "SELECT
            (SELECT count(*) FROM attendance_entries e
             JOIN attendance_batches b ON b.id = e.batch_id AND b.org_id = e.org_id
             JOIN employees emp ON emp.id = e.employee_id AND emp.org_id = e.org_id
             WHERE b.undone_at IS NULL AND e.created_by = $1
               AND e.work_date >= $2 AND e.work_date < $3
               AND ($4::uuid IS NULL OR emp.home_branch_id = $4))
          + (SELECT count(*) FROM attendance_exception_resolutions r
             JOIN attendance_exceptions ex ON ex.id = r.exception_id AND ex.org_id = r.org_id
             WHERE r.actor_user_id = $1 AND ex.work_date >= $2 AND ex.work_date < $3
               AND ($4::uuid IS NULL OR ex.branch_id = $4))
          + (SELECT count(*) FROM attendance_overtime_approvals a
             JOIN employees emp ON emp.id = a.employee_id AND emp.org_id = a.org_id
             WHERE a.recorded_by = $1 AND a.cancels_id IS NULL
               AND NOT EXISTS (SELECT 1 FROM attendance_overtime_approvals c
                               WHERE c.org_id = a.org_id AND c.cancels_id = a.id)
               AND a.work_date >= $2 AND a.work_date < $3
               AND ($4::uuid IS NULL OR emp.home_branch_id = $4))
          + (SELECT count(*) FROM attendance_substitutions
             WHERE created_by = $1 AND status = 'ASSIGNED'
               AND cover_date >= $2 AND cover_date < $3
               AND ($4::uuid IS NULL OR branch_id = $4))",
    )
    .bind(actor_user_id)
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(total)
}

pub(crate) async fn preflight_guard(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor_user_id: Uuid,
    month: Date,
    next_month: Date,
    branch_scope: Option<Uuid>,
) -> Result<CloseGuardPreflight, AttendanceStoreError> {
    let state_digest =
        digest::compute_close_state_digest(tx, month, next_month, branch_scope).await?;
    let prepared = actor_prepared_count(tx, actor_user_id, month, next_month, branch_scope).await?;
    let self_prepared = prepared > 0;
    let other_holders = holders::resolve_authorized_close_holders_in_tx(
        tx,
        org_id,
        actor_user_id,
        branch_scope,
        false,
    )
    .await?;
    let other_close_holders = i64::try_from(other_holders.len()).unwrap_or(i64::MAX);
    let second_person_required = self_prepared && other_close_holders > 0;
    let sole_holder_step_up_required = self_prepared && other_close_holders == 0;
    let second_person_attestation = attestation::latest_valid_attestation_in_tx(
        tx,
        month,
        branch_scope,
        &state_digest,
        &other_holders,
    )
    .await?;
    let step_up_binding = sole_holder_step_up_required
        .then(|| digest::close_step_up_binding_read(org_id, month, branch_scope));
    Ok(CloseGuardPreflight {
        self_prepared,
        other_close_holders,
        second_person_required,
        sole_holder_step_up_required,
        state_digest,
        second_person_attestation,
        step_up_binding,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn enforce_close_guard(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor_user_id: Uuid,
    month: Date,
    next_month: Date,
    branch_scope: Option<Uuid>,
    second_attestation_id: Option<Uuid>,
    passkey_step_up: Option<&PasskeyService>,
    step_up: Option<MobilePasskeyStepUpEnvelope>,
) -> Result<CloseGuardResolution, AttendanceStoreError> {
    let prepared = actor_prepared_count(tx, actor_user_id, month, next_month, branch_scope).await?;
    if prepared == 0 {
        return Ok(CloseGuardResolution {
            mode: "UNPREPARED_SELF",
            second_attester_user_id: None,
            second_attestation_id: None,
            step_up_receipt_id: None,
        });
    }
    let other_holders = holders::resolve_authorized_close_holders_in_tx(
        tx,
        org_id,
        actor_user_id,
        branch_scope,
        true,
    )
    .await?;
    if !other_holders.is_empty() {
        let Some(att_id) = second_attestation_id else {
            return Err(AttendanceStoreError::SecondPersonRequired);
        };
        let state_digest =
            digest::compute_close_state_digest(tx, month, next_month, branch_scope).await?;
        let (verified_id, attester_id) = attestation::verify_second_attestation_in_tx(
            tx,
            org_id,
            actor_user_id,
            month,
            branch_scope,
            &state_digest,
            att_id,
        )
        .await?;
        return Ok(CloseGuardResolution {
            mode: "SECOND_PERSON",
            second_attester_user_id: Some(attester_id),
            second_attestation_id: Some(verified_id),
            step_up_receipt_id: None,
        });
    }
    let Some(envelope) = step_up else {
        return Err(AttendanceStoreError::SoleHolderStepUpRequired);
    };
    let Some(passkeys) = passkey_step_up else {
        return Err(AttendanceStoreError::StepUpUnavailable);
    };
    let expected_binding = digest::close_step_up_binding(org_id, month, branch_scope);
    let ceremony_id = passkeys
        .verify_and_record_step_up_in_tx(tx, envelope, actor_user_id, &expected_binding)
        .await
        .map_err(|error| match error {
            MobilePasskeyStepUpVerificationError::BindingMismatch => {
                AttendanceStoreError::SoleHolderStepUpBindingMismatch
            }
            MobilePasskeyStepUpVerificationError::Auth(AuthError::Sqlx(err)) => {
                AttendanceStoreError::Sql(err)
            }
            MobilePasskeyStepUpVerificationError::Auth(AuthError::Db(err)) => {
                AttendanceStoreError::Database(err)
            }
            MobilePasskeyStepUpVerificationError::Auth(_) => {
                AttendanceStoreError::SoleHolderStepUpInvalid
            }
        })?;
    Ok(CloseGuardResolution {
        mode: "SOLE_HOLDER_STEP_UP",
        second_attester_user_id: None,
        second_attestation_id: None,
        step_up_receipt_id: Some(ceremony_id),
    })
}
