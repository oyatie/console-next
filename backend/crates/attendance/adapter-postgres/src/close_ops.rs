// SPDX-License-Identifier: LicenseRef-Proprietary
//! Month-close preflight, preventive guarded close commit, and read operations
//! for `PgAttendanceStore`.

use console_attendance_application::{
    self as app, CallerScope, CloseMonth, ClosePreflightRead, MonthCloseRead,
};
use console_attendance_domain::AttendanceDateRange;
use console_kernel_core::OrgId;
use console_platform_auth::{MobilePasskeyStepUpEnvelope, PasskeyService};
use console_platform_db::{with_audits, with_org_conn};
use serde_json::json;
use time::{Date, Duration};
use uuid::Uuid;

use crate::close_guard::{attestation, enforce_close_guard, preflight_guard};
use crate::error::map_close_insert_error;
use crate::keys::event;
use crate::{
    AttendanceStoreError, PgAttendanceStore, close_checks, close_checks_read, close_month_lock,
    close_read, close_self_approval, created_period_lock_audit, month_after,
};

impl PgAttendanceStore {
    pub async fn close_checks(
        &self,
        caller: &CallerScope,
        close: &CloseMonth,
    ) -> Result<ClosePreflightRead, AttendanceStoreError> {
        let CloseMonth {
            month: close_month,
            branch_scope,
            ..
        } = close;
        let branch_scope = *branch_scope;
        app::ensure_scope(caller, branch_scope)?;
        let range = AttendanceDateRange::selected_month_with_buffer(close_month)
            .map_err(app::AttendanceApplicationError::from)?;
        let month = range.from;
        let next = month_after(month)?;
        let actor_user_id = caller.user_id;
        let org_id = caller.org_id;
        let org = OrgId::from_uuid(org_id);
        with_org_conn::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let checks = close_checks(tx, month, branch_scope).await?;
                let guard =
                    preflight_guard(tx, org_id, actor_user_id, month, next, branch_scope).await?;
                let mut check_reads = close_checks_read(&checks);
                check_reads.push(guard.check_read());
                let can_close = checks.ready()
                    && (!guard.second_person_required || guard.second_person_attestation.is_some());
                Ok(ClosePreflightRead {
                    month,
                    branch_id: branch_scope,
                    checks: check_reads,
                    can_close,
                    self_prepared: guard.self_prepared,
                    other_close_holders: guard.other_close_holders,
                    second_person_required: guard.second_person_required,
                    sole_holder_step_up_required: guard.sole_holder_step_up_required,
                    state_digest: guard.state_digest,
                    second_person_attestation: guard.second_person_attestation,
                    step_up_binding: guard.step_up_binding,
                })
            })
        })
        .await
    }

    pub async fn close_month(
        &self,
        caller: &CallerScope,
        close: CloseMonth,
    ) -> Result<MonthCloseRead, AttendanceStoreError> {
        self.close_month_with_step_up(caller, close, None, None)
            .await
    }

    pub async fn close_month_with_step_up(
        &self,
        caller: &CallerScope,
        close: CloseMonth,
        passkey_step_up: Option<PasskeyService>,
        step_up: Option<MobilePasskeyStepUpEnvelope>,
    ) -> Result<MonthCloseRead, AttendanceStoreError> {
        let CloseMonth {
            month: close_month,
            branch_scope: branch,
            attest,
            second_attestation_id,
        } = close;
        if !attest {
            return Err(AttendanceStoreError::Application(
                app::AttendanceApplicationError::MissingAttestation,
            ));
        }
        app::ensure_scope(caller, branch)?;
        let month = AttendanceDateRange::selected_month_with_buffer(&close_month)
            .map_err(app::AttendanceApplicationError::from)?
            .from;
        let next = month_after(month)?;
        let last = next - Duration::days(1);
        let org = OrgId::from_uuid(caller.org_id);
        let caller = caller.clone();
        let id = Uuid::new_v4();
        with_audits::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                close_month_lock(tx, caller.org_id, month).await?;
                let checks = close_checks(tx, month, branch).await?;
                if !checks.ready() {
                    return Err(AttendanceStoreError::CloseBlocked);
                }
                let guard = enforce_close_guard(
                    tx,
                    caller.org_id,
                    caller.user_id,
                    month,
                    next,
                    branch,
                    second_attestation_id,
                    passkey_step_up.as_ref(),
                    step_up,
                )
                .await?;
                let checks_json = json!({
                    "open_exceptions": checks.open_exceptions,
                    "pending_leave": checks.pending_leave,
                    "already_closed": checks.already_closed,
                });
                let (lock_id, created_period_lock) = if branch.is_some() {
                    (None, false)
                } else {
                    attestation::ensure_org_period_lock(tx, &caller, &close_month, month, last)
                        .await?
                };
                let inserted = sqlx::query_as(
                    "INSERT INTO attendance_month_closes \
                     (id,org_id,month,branch_id,checks,attested_by,period_lock_id,\
                      second_attester_user_id,second_attestation_id,close_guard_mode,\
                      step_up_receipt_id) \
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) \
                     ON CONFLICT (org_id,month,branch_id) DO NOTHING \
                     RETURNING attested_at,closed_at",
                )
                .bind(id)
                .bind(caller.org_id)
                .bind(month)
                .bind(branch)
                .bind(&checks_json)
                .bind(caller.user_id)
                .bind(lock_id)
                .bind(guard.second_attester_user_id)
                .bind(guard.second_attestation_id)
                .bind(guard.mode)
                .bind(guard.step_up_receipt_id)
                .fetch_optional(tx.as_mut())
                .await
                .map_err(map_close_insert_error)?;
                let (attested_at, closed_at) = inserted.ok_or(AttendanceStoreError::Conflict)?;
                if let Some(att_id) = guard.second_attestation_id {
                    attestation::consume_attestation_in_tx(tx, att_id, caller.user_id, id).await?;
                }
                if guard.mode == "SOLE_HOLDER_STEP_UP" {
                    close_self_approval::record_if_self_prepared(
                        tx,
                        org,
                        caller.user_id,
                        id,
                        month,
                        next,
                        branch,
                    )
                    .await?;
                }
                let view = MonthCloseRead {
                    id,
                    month,
                    branch_id: branch,
                    checks: close_checks_read(&checks),
                    attested_by: caller.user_id,
                    attested_at,
                    period_lock_id: lock_id,
                    closed_at,
                    amendments: Vec::new(),
                    second_attester_user_id: guard.second_attester_user_id,
                    second_attestation_id: guard.second_attestation_id,
                    close_guard_mode: Some(guard.mode.to_owned()),
                    step_up_receipt_id: guard.step_up_receipt_id,
                };
                let mut audits = vec![event(
                    &caller,
                    "attendance.close.confirm",
                    "attendance_month_close",
                    id,
                    branch,
                    Some(json!({
                        "periodLockId": lock_id,
                        "closeGuardMode": guard.mode,
                        "secondAttesterUserId": guard.second_attester_user_id,
                        "secondAttestationId": guard.second_attestation_id,
                        "stepUpReceiptId": guard.step_up_receipt_id,
                    })),
                )?];
                if guard.mode == "SOLE_HOLDER_STEP_UP" {
                    audits.push(event(
                        &caller,
                        "attendance.close.sole_holder_step_up",
                        "attendance_month_close",
                        id,
                        branch,
                        Some(json!({
                            "month": close_month,
                            "stepUpReceiptId": guard.step_up_receipt_id,
                        })),
                    )?);
                }
                if let Some(audit) =
                    created_period_lock_audit(&caller, created_period_lock, lock_id, month, last)?
                {
                    audits.push(audit);
                }
                Ok((view, audits))
            })
        })
        .await
    }

    pub async fn list_closes(
        &self,
        caller: &CallerScope,
        branch_id: Option<Uuid>,
        month: Date,
    ) -> Result<Vec<MonthCloseRead>, AttendanceStoreError> {
        app::ensure_scope(caller, branch_id)?;
        let org = OrgId::from_uuid(caller.org_id);
        with_org_conn::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let rows = sqlx::query(
                    "SELECT id,month,branch_id,checks,attested_by,attested_at,period_lock_id,\
                            closed_at,second_attester_user_id,second_attestation_id,\
                            close_guard_mode,step_up_receipt_id \
                     FROM attendance_month_closes \
                     WHERE (branch_id IS NULL OR branch_id=$1) AND month=$2 \
                     ORDER BY month DESC",
                )
                .bind(branch_id)
                .bind(month)
                .fetch_all(tx.as_mut())
                .await?;
                let mut result = Vec::with_capacity(rows.len());
                for row in &rows {
                    result.push(close_read(tx, row).await?);
                }
                Ok(result)
            })
        })
        .await
    }
}
