// SPDX-License-Identifier: LicenseRef-Proprietary
//! Preventive 2nd-person month-close gate and sole-holder passkey step-up
//! receipt verification for `POST /api/v1/attendance/closes`.

use console_attendance_application::CloseCheckRead;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::AttendanceStoreError;

const CLOSE_HOLDER_PREDICATE: &str = "(
    u.roles && ARRAY['SUPER_ADMIN', 'EXECUTIVE']::text[]
    OR (
        $2::uuid IS NOT NULL
        AND u.roles && ARRAY['ADMIN']::text[]
        AND EXISTS (
            SELECT 1 FROM user_branches ub
            WHERE ub.user_id = u.id AND ub.branch_id = $2
        )
    )
    OR EXISTS (
        SELECT 1
        FROM user_role_assignments ura
        JOIN policy_roles pr
          ON pr.org_id = ura.org_id AND pr.id = ura.role_id AND pr.status = 'ACTIVE'
        JOIN policy_role_permissions prp
          ON prp.org_id = pr.org_id AND prp.role_id = pr.id
        WHERE ura.org_id = u.org_id
          AND ura.user_id = u.id
          AND prp.feature_key = 'period_lock_manage'
          AND prp.permission_level IN ('ALLOW', 'LIMITED')
    )
)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CloseGuardPreflight {
    pub self_prepared: bool,
    pub other_close_holders: i64,
    pub second_person_required: bool,
    pub sole_holder_step_up_required: bool,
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
            CloseCheckRead {
                key: "second_person_attestation".into(),
                ok: false,
                warn: Some(false),
                note: Some("second_person_required".into()),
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

async fn count_other_close_holders(
    tx: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    branch_scope: Option<Uuid>,
) -> Result<i64, AttendanceStoreError> {
    let sql = format!(
        "SELECT count(DISTINCT u.id) FROM users u WHERE u.id <> $1 AND u.is_active = true AND {CLOSE_HOLDER_PREDICATE}"
    );
    let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(&*sql))
        .bind(actor_user_id)
        .bind(branch_scope)
        .fetch_one(tx.as_mut())
        .await?;
    Ok(count)
}

async fn is_authorized_second_attester(
    tx: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    candidate_user_id: Uuid,
    branch_scope: Option<Uuid>,
) -> Result<bool, AttendanceStoreError> {
    if candidate_user_id == actor_user_id {
        return Ok(false);
    }
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = $1 AND u.is_active = true AND {CLOSE_HOLDER_PREDICATE})"
    );
    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(&*sql))
        .bind(candidate_user_id)
        .bind(branch_scope)
        .fetch_one(tx.as_mut())
        .await?;
    Ok(ok)
}

async fn verify_sole_holder_step_up_receipt(
    tx: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    receipt_id: Uuid,
) -> Result<bool, AttendanceStoreError> {
    let valid_ceremony: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM auth_webauthn_ceremonies c
            WHERE c.id = $1 AND c.user_id = $2
              AND c.consumed_at IS NOT NULL
              AND c.consumed_at >= now() - interval '15 minutes'
        )",
    )
    .bind(receipt_id)
    .bind(actor_user_id)
    .fetch_one(tx.as_mut())
    .await?;
    if !valid_ceremony {
        return Ok(false);
    }
    let reused: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM attendance_month_closes WHERE step_up_receipt_id = $1)",
    )
    .bind(receipt_id)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(!reused)
}

pub(crate) async fn preflight_guard(
    tx: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    month: Date,
    next_month: Date,
    branch_scope: Option<Uuid>,
) -> Result<CloseGuardPreflight, AttendanceStoreError> {
    let prepared = actor_prepared_count(tx, actor_user_id, month, next_month, branch_scope).await?;
    let self_prepared = prepared > 0;
    let other_close_holders = count_other_close_holders(tx, actor_user_id, branch_scope).await?;
    Ok(CloseGuardPreflight {
        self_prepared,
        other_close_holders,
        second_person_required: self_prepared && other_close_holders > 0,
        sole_holder_step_up_required: self_prepared && other_close_holders == 0,
    })
}

pub(crate) async fn enforce_close_guard(
    tx: &mut Transaction<'_, Postgres>,
    actor_user_id: Uuid,
    month: Date,
    next_month: Date,
    branch_scope: Option<Uuid>,
    second_attester_user_id: Option<Uuid>,
    step_up_receipt_id: Option<Uuid>,
) -> Result<CloseGuardResolution, AttendanceStoreError> {
    let status = preflight_guard(tx, actor_user_id, month, next_month, branch_scope).await?;
    if !status.self_prepared {
        return Ok(CloseGuardResolution {
            mode: "UNPREPARED_SELF",
            second_attester_user_id: None,
            step_up_receipt_id: None,
        });
    }
    if status.other_close_holders > 0 {
        let Some(second_id) = second_attester_user_id else {
            return Err(AttendanceStoreError::SecondPersonRequired);
        };
        if !is_authorized_second_attester(tx, actor_user_id, second_id, branch_scope).await? {
            return Err(AttendanceStoreError::SecondPersonRequired);
        }
        return Ok(CloseGuardResolution {
            mode: "SECOND_PERSON",
            second_attester_user_id: Some(second_id),
            step_up_receipt_id: None,
        });
    }
    let Some(receipt_id) = step_up_receipt_id else {
        return Err(AttendanceStoreError::SoleHolderStepUpRequired);
    };
    if !verify_sole_holder_step_up_receipt(tx, actor_user_id, receipt_id).await? {
        return Err(AttendanceStoreError::SoleHolderStepUpInvalid);
    }
    Ok(CloseGuardResolution {
        mode: "SOLE_HOLDER_STEP_UP",
        second_attester_user_id: None,
        step_up_receipt_id: Some(receipt_id),
    })
}
