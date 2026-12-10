// SPDX-License-Identifier: LicenseRef-Proprietary
//! Self-approval detection on attendance month close: raises an idempotent
//! `anomaly.self_approval` finding whenever the user attesting a close also
//! prepared, edited, resolved, or approved attendance inputs inside that month
//! and branch scope.

use console_kernel_core::OrgId;
use console_platform_db::{OpenFinding, upsert_open_finding_best_effort_tx};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::AttendanceStoreError;

pub(crate) async fn record_if_self_prepared(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor_user_id: Uuid,
    close_id: Uuid,
    month: Date,
    next_month: Date,
    branch_scope: Option<Uuid>,
) -> Result<(), AttendanceStoreError> {
    let entries: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attendance_entries e \
         JOIN attendance_batches b ON b.id = e.batch_id AND b.org_id = e.org_id \
         JOIN employees emp ON emp.id = e.employee_id AND emp.org_id = e.org_id \
         WHERE b.undone_at IS NULL AND e.created_by = $1 \
           AND e.work_date >= $2 AND e.work_date < $3 \
           AND ($4::uuid IS NULL OR emp.home_branch_id = $4)",
    )
    .bind(actor_user_id)
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_one(tx.as_mut())
    .await?;

    let resolutions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attendance_exception_resolutions r \
         JOIN attendance_exceptions ex ON ex.id = r.exception_id AND ex.org_id = r.org_id \
         WHERE r.actor_user_id = $1 AND ex.work_date >= $2 AND ex.work_date < $3 \
           AND ($4::uuid IS NULL OR ex.branch_id = $4)",
    )
    .bind(actor_user_id)
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_one(tx.as_mut())
    .await?;

    let overtime: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attendance_overtime_approvals a \
         JOIN employees emp ON emp.id = a.employee_id AND emp.org_id = a.org_id \
         WHERE a.recorded_by = $1 AND a.cancels_id IS NULL \
           AND NOT EXISTS (SELECT 1 FROM attendance_overtime_approvals c \
                           WHERE c.org_id = a.org_id AND c.cancels_id = a.id) \
           AND a.work_date >= $2 AND a.work_date < $3 \
           AND ($4::uuid IS NULL OR emp.home_branch_id = $4)",
    )
    .bind(actor_user_id)
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_one(tx.as_mut())
    .await?;

    let substitutions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attendance_substitutions \
         WHERE created_by = $1 AND status = 'ASSIGNED' \
           AND cover_date >= $2 AND cover_date < $3 \
           AND ($4::uuid IS NULL OR branch_id = $4)",
    )
    .bind(actor_user_id)
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_one(tx.as_mut())
    .await?;

    if entries + resolutions + overtime + substitutions == 0 {
        return Ok(());
    }
    let entity_id = close_id.to_string();
    upsert_open_finding_best_effort_tx(
        tx,
        org,
        OpenFinding {
            detector_id: "anomaly.self_approval",
            entity_type: "attendance_month_close",
            entity_id: &entity_id,
            branch_id: branch_scope,
            subject_user_id: Some(actor_user_id),
            score: 1.0,
            severity: "HIGH",
            evidence: json!({
                "action": "attendance.close.confirm",
                "month": month.to_string(),
                "branch_id": branch_scope,
                "attested_by": actor_user_id,
                "self_prepared": {
                    "entries": entries,
                    "exception_resolutions": resolutions,
                    "overtime_approvals": overtime,
                    "substitutions": substitutions,
                },
            }),
        },
    )
    .await?;
    Ok(())
}
