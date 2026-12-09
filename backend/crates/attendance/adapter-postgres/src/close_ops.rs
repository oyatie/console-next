// SPDX-License-Identifier: LicenseRef-Proprietary
//! Month-close preflight, preventive 2nd-person attestation close, and read
//! operations for `PgAttendanceStore`.

use console_attendance_application::{
    self as app, CallerScope, CloseMonth, ClosePreflightRead, MonthCloseRead,
};
use console_attendance_domain::AttendanceDateRange;
use console_kernel_core::OrgId;
use console_platform_db::{with_audits, with_org_conn};
use serde_json::json;
use time::{Date, Duration};
use uuid::Uuid;

use crate::close_guard::{enforce_close_guard, preflight_guard};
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
        let org = OrgId::from_uuid(caller.org_id);
        with_org_conn::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let checks = close_checks(tx, month, branch_scope).await?;
                let guard = preflight_guard(tx, actor_user_id, month, next, branch_scope).await?;
                let mut check_reads = close_checks_read(&checks);
                check_reads.push(guard.check_read());
                Ok(ClosePreflightRead {
                    month,
                    branch_id: branch_scope,
                    checks: check_reads,
                    can_close: checks.ready() && !guard.second_person_required,
                    self_prepared: guard.self_prepared,
                    other_close_holders: guard.other_close_holders,
                    second_person_required: guard.second_person_required,
                    sole_holder_step_up_required: guard.sole_holder_step_up_required,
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
        let CloseMonth {
            month: close_month,
            branch_scope: branch,
            attest,
            second_attester_user_id,
            step_up_receipt_id,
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
                    caller.user_id,
                    month,
                    next,
                    branch,
                    second_attester_user_id,
                    step_up_receipt_id,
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
                    console_platform_db::lock_period_lock_key(
                        tx,
                        console_platform_db::PeriodLockDomain::Payroll,
                        caller.org_id,
                    )
                    .await?;
                    let existing: Option<Uuid> = sqlx::query_scalar(
                        "SELECT id FROM period_locks WHERE domain='payroll' AND pay_group_id IS NULL \
                         AND unlocked_at IS NULL AND period_start = $1 AND period_end = $2 \
                         ORDER BY locked_at DESC LIMIT 1",
                    )
                    .bind(month)
                    .bind(last)
                    .fetch_optional(tx.as_mut())
                    .await?;
                    match existing {
                        Some(id) => (Some(id), false),
                        None => {
                            let overlaps: i64 = sqlx::query_scalar(
                                "SELECT count(*) FROM period_locks WHERE domain='payroll' \
                                 AND period_lock_effective(period_locks) \
                                 AND period_start <= $2 AND period_end >= $1",
                            )
                            .bind(month)
                            .bind(last)
                            .fetch_one(tx.as_mut())
                            .await?;
                            if overlaps != 0 {
                                return Err(AttendanceStoreError::Conflict);
                            }
                            let id = sqlx::query_scalar(
                                "INSERT INTO period_locks \
                                 (org_id,domain,period_start,period_end,reason,locked_by) \
                                 VALUES ($1,'payroll',$2,$3,$4,$5) RETURNING id",
                            )
                            .bind(caller.org_id)
                            .bind(month)
                            .bind(last)
                            .bind(format!("attendance close {close_month}"))
                            .bind(caller.user_id)
                            .fetch_one(tx.as_mut())
                            .await?;
                            (Some(id), true)
                        }
                    }
                };
                let inserted = sqlx::query_as(
                    "INSERT INTO attendance_month_closes \
                     (id,org_id,month,branch_id,checks,attested_by,period_lock_id,\
                      second_attester_user_id,close_guard_mode,step_up_receipt_id) \
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) \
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
                .bind(guard.mode)
                .bind(guard.step_up_receipt_id)
                .fetch_optional(tx.as_mut())
                .await?;
                let (attested_at, closed_at) = inserted.ok_or(AttendanceStoreError::Conflict)?;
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
                            closed_at,second_attester_user_id,close_guard_mode,step_up_receipt_id \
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
