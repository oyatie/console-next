// SPDX-License-Identifier: LicenseRef-Proprietary
//! Fresh passkey step-up verification for high-impact payroll lifecycle commands,
//! governed by tenant setting `approval.step_up.payroll_run` (default `false`).

use axum::http::StatusCode;
pub(crate) use console_platform_auth::StepUpAssertionRequest;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::require_run_in_tx;
use crate::{PayrollRestState, RestError};

#[derive(Debug, Default, Deserialize)]
pub(crate) struct IssuePayslipsBody {
    #[serde(default)]
    pub(crate) step_up: Option<StepUpAssertionRequest>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DecisionBody {
    pub(crate) decision: String,
    pub(crate) reason: Option<String>,
    #[serde(default)]
    pub(crate) expected_step_id: Option<Uuid>,
    #[serde(default)]
    pub(crate) expected_version: Option<String>,
    #[serde(default)]
    pub(crate) step_up: Option<StepUpAssertionRequest>,
}

pub(crate) fn parse_optional_issue_body(
    bytes: &[u8],
) -> Result<Option<StepUpAssertionRequest>, RestError> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let body: IssuePayslipsBody = serde_json::from_slice(bytes).map_err(|err| {
        RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            format!("invalid issue-payslips request body: {err}"),
        )
    })?;
    Ok(body.step_up)
}

/// Checks run access and existence first so unauthorized or out-of-scope callers
/// receive 403/404 rather than leaking existence through a 428 step-up prompt,
/// then enforces fresh passkey step-up when `approval.step_up.payroll_run` is enabled.
pub(crate) async fn require_run_and_optional_step_up(
    state: &PayrollRestState,
    principal: &Principal,
    run_id: Uuid,
    step_up: Option<StepUpAssertionRequest>,
    action_label: &'static str,
) -> Result<bool, RestError> {
    let (org, actor) = (principal.org_id, principal.user_id);
    let required = with_org_conn::<_, bool, RestError>(state.store.pool(), org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
            let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
                .fetch_one(tx.as_mut())
                .await
                .map_err(console_platform_db::DbError::from)?;
            let resolved = resolve_in_tx(
                tx.as_mut(),
                org,
                &[SettingKey::ApprovalStepUpPayrollRun],
                None,
                now,
            )
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "payroll step-up setting resolution failed");
                RestError::unavailable("payroll policy resolution is unavailable")
            })?;
            Ok(matches!(
                resolved.get(&SettingKey::ApprovalStepUpPayrollRun),
                Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
            ))
        })
    })
    .await?;
    if required {
        verify_step_up(state, principal, step_up, action_label).await?;
    }
    Ok(required)
}

pub(crate) async fn verify_step_up(
    state: &PayrollRestState,
    principal: &Principal,
    step_up: Option<StepUpAssertionRequest>,
    action_label: &'static str,
) -> Result<(), RestError> {
    let step_up = step_up.ok_or_else(|| {
        RestError::new(
            StatusCode::PRECONDITION_REQUIRED,
            "passkey_step_up_required",
            format!("{action_label} requires a fresh passkey step-up"),
        )
    })?;
    let verifier = state.passkey_step_up.as_ref().ok_or_else(|| {
        RestError::unavailable("passkey step-up is not configured for the payroll API")
    })?;
    verifier
        .verify_step_up_for_user(
            state.store.pool(),
            step_up.ceremony_id,
            step_up.credential,
            *principal.user_id.as_uuid(),
        )
        .await
        // Distinct from `unauthorized` so clients do not mistake a failed
        // passkey ceremony for an expired access token.
        .map_err(|_| {
            RestError::new(
                StatusCode::UNAUTHORIZED,
                "passkey_step_up_failed",
                "passkey step-up failed",
            )
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_empty_object_issue_bodies_parse_without_step_up() {
        assert!(parse_optional_issue_body(b"").unwrap().is_none());
        assert!(parse_optional_issue_body(b"{}").unwrap().is_none());
    }

    #[test]
    fn malformed_issue_body_returns_validation_error() {
        let err = parse_optional_issue_body(b"{bad json").unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
    }
}
