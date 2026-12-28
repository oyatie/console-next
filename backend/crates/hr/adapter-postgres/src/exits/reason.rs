//! The exit reason an exit report gives (EMP-UI 14): a BW-07 `exit_reason`
//! code, system or the tenant's active one, with the report's note when the
//! code requires one. Checked inside the report's transaction.

use console_kernel_core::{KernelError, OrgId};
use console_platform_authz::Principal;
use console_settings_domain::code_lists::{ReasonDomain, ValidReason};
use sqlx::{Postgres, Transaction};

use super::types::EmployeeExitCaseResponse;
use crate::HrError;
use crate::lifecycle::title_reason::{recorded_reason, validate_reason_code};

/// The trimmed code, or `None`; 422 `reason_code_invalid` /
/// `reason_note_required` keep their codes.
pub(super) async fn checked_exit_reason(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    code: Option<&str>,
    note: &str,
) -> Result<Option<ValidReason>, HrError> {
    let Some(code) = code.map(str::trim) else {
        return Ok(None);
    };
    validate_reason_code(tx.as_mut(), org, ReasonDomain::ExitReason, code, Some(note))
        .await
        .map(Some)
}

/// Whoever confirms without being shown the reported reason names none: they would not know that they replace it,
/// nor learn it by trying.
///
/// # Errors
/// 409 `exit_reason_reported`.
pub(super) fn keeps_unread_reason(
    case: EmployeeExitCaseResponse,
    reader: &Principal,
) -> Result<(), HrError> {
    let shown = case.for_reader(reader);
    if !shown.reason_withheld || shown.reason_missing {
        return Ok(());
    }
    Err(crate::lifecycle::title_reason::coded(
        KernelError::conflict("the exit was reported with a reason")
            .with_code("exit_reason_reported")
            .with_field("exit_reason_code"),
    ))
}

/// HR resolves a missing report reason or replaces it before the case takes effect.
pub(super) async fn confirmation_reason(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    context: &console_hr_domain::exits::case::ExitCaseContext,
    supplied: Option<&str>,
) -> Result<ValidReason, HrError> {
    let stored: Option<String> = sqlx::query_scalar(
        "SELECT exit_reason_code FROM employee_exit_cases WHERE org_id=$1 AND id=$2",
    )
    .bind(org.as_uuid())
    .bind(context.id)
    .fetch_one(tx.as_mut())
    .await?;
    let code = supplied.or(stored.as_deref()).ok_or_else(|| {
        super::guards::record_refusal(org, context.employee_id, "confirm", "exit_reason_required");
        HrError {
            refusals: Some(Box::new(
                serde_json::json!([{ "field": "exit_reason_code" }]),
            )),
            ..crate::lifecycle::title_reason::coded(
                console_kernel_core::KernelError::validation(
                    "an exit reason is required for HR confirmation",
                )
                .with_code("exit_reason_required")
                .with_field("exit_reason_code"),
            )
        }
    })?;
    let (tx, code) = (tx.as_mut(), code.trim());
    let note = Some(context.site_manager_note.as_str());
    if stored.as_deref() == Some(code) {
        return recorded_reason(tx, org, ReasonDomain::ExitReason, code, note).await;
    }
    validate_reason_code(tx, org, ReasonDomain::ExitReason, code, note).await
}
