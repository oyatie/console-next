// SPDX-License-Identifier: LicenseRef-Proprietary
//! Deterministic state-digest hashing for attendance month closes and
//! canonical bound passkey step-up payload hashes.

use console_attendance_application::CloseStepUpBindingRead;
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::AttendanceStoreError;

fn update_section(hasher: &mut Sha256, tag: &str, rows: &[String]) {
    hasher.update(tag.as_bytes());
    hasher.update(b"\n");
    for row in rows {
        hasher.update((row.len() as u64).to_be_bytes());
        hasher.update(row.as_bytes());
        hasher.update(b"\n");
    }
}

pub(crate) fn month_ym(month: Date) -> String {
    format!("{:04}-{:02}", month.year(), u8::from(month.month()))
}

pub(crate) fn close_step_up_payload_hash(
    org_id: Uuid,
    month: Date,
    branch_scope: Option<Uuid>,
) -> String {
    let ym = month_ym(month);
    let scope = branch_scope
        .map(|id| id.to_string())
        .unwrap_or_else(|| "org".to_owned());
    let canonical = format!("ATTENDANCE_CLOSE\n{org_id}\n{ym}\n{scope}");
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

pub(crate) fn close_step_up_binding(
    org_id: Uuid,
    month: Date,
    branch_scope: Option<Uuid>,
) -> MobilePasskeyStepUpBinding {
    MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::ExceptionDecide,
        branch_scope.unwrap_or(Uuid::nil()),
        close_step_up_payload_hash(org_id, month, branch_scope),
    )
}

pub(crate) fn close_step_up_binding_read(
    org_id: Uuid,
    month: Date,
    branch_scope: Option<Uuid>,
) -> CloseStepUpBindingRead {
    let payload_hash = close_step_up_payload_hash(org_id, month, branch_scope);
    CloseStepUpBindingRead {
        action_kind: MobileStepUpActionKind::ExceptionDecide.as_wire().to_owned(),
        object_id: branch_scope.unwrap_or(Uuid::nil()),
        reason_key: MobileStepUpActionKind::ExceptionDecide
            .expected_reason_key()
            .to_owned(),
        payload_hash,
    }
}

/// Computes a deterministic SHA-256 hex digest over every close-relevant
/// attendance and leave record in `(month, branch_scope)`. Any edit, undo,
/// resolution, overtime decision, substitution change, or leave status change
/// alters the digest and invalidates prior second-person attestations.
pub(crate) async fn compute_close_state_digest(
    tx: &mut Transaction<'_, Postgres>,
    month: Date,
    next_month: Date,
    branch_scope: Option<Uuid>,
) -> Result<String, AttendanceStoreError> {
    let mut hasher = Sha256::new();
    let scope_label = branch_scope
        .map(|id| id.to_string())
        .unwrap_or_else(|| "org".to_owned());
    hasher.update(
        format!(
            "ATTENDANCE_CLOSE_STATE_V1\n{}\n{scope_label}\n",
            month_ym(month)
        )
        .as_bytes(),
    );

    let entries: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws('|',
                e.id::text,
                e.batch_id::text,
                e.employee_id::text,
                e.work_date::text,
                e.kind,
                e.segments::text,
                COALESCE(e.supersedes_id::text, ''),
                e.created_by::text,
                to_char(e.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
                COALESCE(to_char(b.undone_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), '')
            )
         FROM attendance_entries e
         JOIN attendance_batches b ON b.id = e.batch_id AND b.org_id = e.org_id
         JOIN employees emp ON emp.id = e.employee_id AND emp.org_id = e.org_id
         WHERE e.work_date >= $1 AND e.work_date < $2
           AND ($3::uuid IS NULL OR emp.home_branch_id = $3)
         ORDER BY e.id ASC",
    )
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_all(tx.as_mut())
    .await
    .map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    update_section(&mut hasher, "ENTRIES", &entries);

    let exceptions: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws('|',
                id::text,
                kind,
                status,
                employee_id::text,
                COALESCE(branch_id::text, ''),
                work_date::text,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')
            )
         FROM attendance_exceptions
         WHERE work_date >= $1 AND work_date < $2
           AND ($3::uuid IS NULL OR branch_id = $3)
         ORDER BY id ASC",
    )
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_all(tx.as_mut())
    .await
    .map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    update_section(&mut hasher, "EXCEPTIONS", &exceptions);

    let resolutions: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws('|',
                r.id::text,
                r.exception_id::text,
                r.action,
                COALESCE(r.ot_hours::text, ''),
                r.actor_user_id::text,
                to_char(r.resolved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')
            )
         FROM attendance_exception_resolutions r
         JOIN attendance_exceptions ex ON ex.id = r.exception_id AND ex.org_id = r.org_id
         WHERE ex.work_date >= $1 AND ex.work_date < $2
           AND ($3::uuid IS NULL OR ex.branch_id = $3)
         ORDER BY r.id ASC",
    )
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_all(tx.as_mut())
    .await
    .map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    update_section(&mut hasher, "RESOLUTIONS", &resolutions);

    let overtime: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws('|',
                a.id::text,
                a.employee_id::text,
                a.work_date::text,
                a.from_minutes::text,
                a.to_minutes::text,
                a.recorded_by::text,
                to_char(a.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
                COALESCE(a.cancels_id::text, '')
            )
         FROM attendance_overtime_approvals a
         JOIN employees emp ON emp.id = a.employee_id AND emp.org_id = a.org_id
         WHERE a.work_date >= $1 AND a.work_date < $2
           AND ($3::uuid IS NULL OR emp.home_branch_id = $3)
         ORDER BY a.id ASC",
    )
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_all(tx.as_mut())
    .await
    .map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    update_section(&mut hasher, "OVERTIME", &overtime);

    let substitutions: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws('|',
                id::text,
                COALESCE(branch_id::text, ''),
                cover_date::text,
                from_minutes::text,
                to_minutes::text,
                covered_employee_id::text,
                COALESCE(worker_employee_id::text, ''),
                status,
                created_by::text,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')
            )
         FROM attendance_substitutions
         WHERE cover_date >= $1 AND cover_date < $2
           AND ($3::uuid IS NULL OR branch_id = $3)
         ORDER BY id ASC",
    )
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_all(tx.as_mut())
    .await
    .map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    update_section(&mut hasher, "SUBSTITUTIONS", &substitutions);

    let leave: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws('|',
                id::text,
                branch_id::text,
                subject_employee_id::text,
                leave_type,
                days::text,
                start_date::text,
                end_date::text,
                status,
                COALESCE(decided_by::text, ''),
                COALESCE(to_char(decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), ''),
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')
            )
         FROM leave_requests
         WHERE start_date < $2 AND end_date >= $1
           AND ($3::uuid IS NULL OR branch_id = $3)
         ORDER BY id ASC",
    )
    .bind(month)
    .bind(next_month)
    .bind(branch_scope)
    .fetch_all(tx.as_mut())
    .await
    .map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    update_section(&mut hasher, "LEAVE", &leave);

    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    #[test]
    fn step_up_binding_is_valid_and_sensitive_to_org_month_and_scope() {
        let org = Uuid::from_u128(1);
        let other_org = Uuid::from_u128(2);
        let branch = Uuid::from_u128(3);
        let oct = Date::from_calendar_date(2026, Month::October, 1).unwrap();
        let nov = Date::from_calendar_date(2026, Month::November, 1).unwrap();

        let b1 = close_step_up_binding(org, oct, None);
        b1.validate().unwrap();
        assert_eq!(b1.action_kind, MobileStepUpActionKind::ExceptionDecide);
        assert_eq!(b1.object_id, Uuid::nil());
        assert_eq!(b1.payload_hash.as_deref().map(str::len), Some(64));

        let b2 = close_step_up_binding(org, oct, Some(branch));
        b2.validate().unwrap();
        assert_eq!(b2.object_id, branch);
        assert_ne!(b1.payload_hash, b2.payload_hash);

        assert_ne!(
            close_step_up_payload_hash(org, oct, None),
            close_step_up_payload_hash(other_org, oct, None)
        );
        assert_ne!(
            close_step_up_payload_hash(org, oct, None),
            close_step_up_payload_hash(org, nov, None)
        );
    }
}
