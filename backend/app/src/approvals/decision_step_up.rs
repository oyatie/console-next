// SPDX-License-Identifier: LicenseRef-Proprietary
//! Step-up verification, and the answers to approval decisions: receipts and HTTP/kernel errors.
use super::super::{Approvals, InboxError};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use console_kernel_core::KernelError;
use console_orgchange_domain::{OrgChangeDetail, OrgChangeStatus};
use console_platform_auth::StepUpAssertionRequest;
use console_platform_authz::Principal;
use serde_json::{Value, json};

pub(super) fn org_change_receipt(decision: &str, detail: &OrgChangeDetail) -> Value {
    let mut receipt = json!({"decision": decision, "status": detail.summary.status.as_db()});
    // What the last approval's check found is kept nowhere: this answer alone says it.
    if detail.summary.status == OrgChangeStatus::Approved {
        receipt["effective_date"] = json!(detail.summary.effective_date.to_string());
        if let Some(found) = &detail.preflight {
            receipt["preflight"] = json!(found);
        }
    }
    receipt
}

pub(in crate::approvals) enum DecisionErr {
    Kernel(KernelError),
    OrgRefusal(console_orgchange_rest::OrgChangeRefusal),
    Http {
        status: StatusCode,
        code: &'static str,
        message: String,
    },
}

impl DecisionErr {
    pub(super) fn into_response(self) -> Response {
        match self {
            Self::Kernel(k) => InboxError::from(k).into_response(),
            Self::OrgRefusal(r) => r.into_response(),
            Self::Http {
                status,
                code,
                message,
            } => crate::http::error::error_response(status, code, message, None),
        }
    }

    pub(in crate::approvals) fn into_kernel(self) -> KernelError {
        match self {
            Self::Kernel(k) => k,
            Self::OrgRefusal(r) => KernelError::conflict(r.code().to_owned()).with_code(r.code()),
            Self::Http {
                status,
                code,
                message,
            } => match status {
                StatusCode::UNAUTHORIZED => KernelError::forbidden(message).with_code(code),
                StatusCode::SERVICE_UNAVAILABLE => {
                    KernelError::unavailable(message).with_code(code)
                }
                _ => KernelError::conflict(message).with_code(code),
            },
        }
    }
}

pub(super) async fn verify_step_up(
    state: &Approvals,
    principal: &Principal,
    step_up: Option<StepUpAssertionRequest>,
) -> Result<(), DecisionErr> {
    let assertion = step_up.ok_or_else(|| DecisionErr::Http {
        status: StatusCode::PRECONDITION_REQUIRED,
        code: "passkey_step_up_required",
        message: "approval requires a fresh passkey step-up".to_owned(),
    })?;
    let verifier = state
        .passkey_step_up
        .as_ref()
        .ok_or_else(|| DecisionErr::Http {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "unavailable",
            message: "passkey step-up is not configured for approvals".to_owned(),
        })?;
    verifier
        .verify_step_up_for_user(
            &state.pool,
            assertion.ceremony_id,
            assertion.credential,
            *principal.user_id.as_uuid(),
        )
        .await
        .map_err(|_| DecisionErr::Http {
            status: StatusCode::UNAUTHORIZED,
            code: "passkey_step_up_failed",
            message: "passkey step-up failed".to_owned(),
        })
}

/// The passkey service and the step-up an only holder's approval verifies in its write,
/// where the step-up's binding to the consent is checked.
pub(in crate::approvals) fn sole_holder_step_up(
    state: &Approvals,
    step_up: Option<Value>,
) -> Result<(console_platform_auth::PasskeyService, Value), DecisionErr> {
    let step_up = step_up.ok_or_else(|| DecisionErr::Http {
        status: StatusCode::PRECONDITION_REQUIRED,
        code: "passkey_step_up_required",
        message: "approving as the only holder requires a passkey step-up bound to the offer"
            .to_owned(),
    })?;
    let passkeys = state
        .passkey_step_up
        .clone()
        .ok_or_else(|| DecisionErr::Http {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "unavailable",
            message: "passkey step-up is not configured for approvals".to_owned(),
        })?;
    Ok((passkeys, step_up))
}

/// The only holder may only approve, and only once they acknowledge what it records.
pub(in crate::approvals) fn admit_sole_holder(
    approve: bool,
    acknowledged: bool,
) -> Result<(), KernelError> {
    if !approve {
        return Err(KernelError::conflict("the only holder may only approve")
            .with_code("approval_decision_unavailable"));
    }
    if !acknowledged {
        return Err(KernelError::validation(
            "sole_holder_acknowledged: approving as the only holder is acknowledged",
        )
        .with_code("acknowledge_sole_holder")
        .with_field("sole_holder_acknowledged"));
    }
    Ok(())
}
