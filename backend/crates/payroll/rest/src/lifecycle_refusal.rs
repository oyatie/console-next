// SPDX-License-Identifier: LicenseRef-Proprietary
//! How a lifecycle or inbox failure answers over HTTP: each refusal keeps its
//! own status and code, and a database failure is logged, never shown.

use axum::http::StatusCode;
use console_inbox_adapter_postgres::PgInboxError;
use console_payroll_adapter_postgres::lifecycle;
use serde_json::json;

use crate::RestError;

impl RestError {
    pub(crate) fn from_lifecycle(err: lifecycle::LifecycleError) -> Self {
        use lifecycle::LifecycleError as E;
        match err {
            E::NotFound => Self::new(StatusCode::NOT_FOUND, "not_found", "run not found"),
            E::PreflightBlocked(preflight) => {
                let details = serde_json::to_value(&preflight).ok();
                Self::new(
                    StatusCode::CONFLICT,
                    "preflight_blocked",
                    "attendance close preflight is blocked",
                )
                .with_details(details)
            }
            E::InvalidState(message) => Self::new(StatusCode::CONFLICT, "invalid_state", message),
            E::ExceptionsOpen(open) => Self::new(
                StatusCode::CONFLICT,
                "exceptions_open",
                format!("{open} exceptions are still open"),
            )
            .with_details(Some(json!({ "open": open }))),
            E::IdentityUnbound
            | E::Refused(_)
            | E::SodViolation
            | E::NothingCalculated
            | E::NoDeliverablePayslips
            | E::StaleVersion
            | E::ApprovalHeadUnresolved(_)
            | E::ApprovalDelegationSodViolation(_) => Self::from_kernel(err.into_kernel_error()),
            E::SourceRefused {
                employee_id,
                ref employee_display_name,
                ref refusal,
            } => {
                let mut details = json!({
                    "employee_id": employee_id,
                    "employee_display_name": employee_display_name,
                });
                if let Some(code) = &refusal.field {
                    details["earning_code"] = json!(code);
                }
                Self::from_kernel(err.into_kernel_error()).with_details(Some(details))
            }
            E::StepUpRequired => Self::new(
                StatusCode::PRECONDITION_REQUIRED,
                "passkey_step_up_required",
                "approval requires a fresh passkey step-up",
            ),
            E::AlreadyResolved => Self::new(
                StatusCode::CONFLICT,
                "already_resolved",
                "exception is already resolved",
            ),
            E::InvalidTransition(message) => {
                Self::new(StatusCode::CONFLICT, "invalid_transition", message)
            }
            E::LegalGate(message) => Self::new(StatusCode::CONFLICT, "legal_gate", message),
            E::Validation(message) => {
                Self::new(StatusCode::UNPROCESSABLE_ENTITY, "validation", message)
            }
            E::AssessmentYearSplit {
                period_end,
                ref attribution_month,
            } => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "assessment_year_split",
                err.to_string(),
            )
            .with_details(Some(json!({
                "period_end": period_end.to_string(),
                "attribution_month": attribution_month,
            }))),
            E::Db(err) => {
                tracing::error!(error = %err, "payroll lifecycle db error");
                Self::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal server error",
                )
            }
        }
    }

    pub(super) fn from_inbox(err: PgInboxError) -> Self {
        match err {
            PgInboxError::Domain(err) => Self::from_kernel(err),
            other => {
                tracing::error!(error = %other, "payslip inbox delivery error");
                Self::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal server error",
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_with_nothing_calculated_is_refused_with_its_own_code() {
        let refusal = RestError::from_lifecycle(lifecycle::LifecycleError::NothingCalculated);
        assert_eq!(
            (refusal.status, refusal.code),
            (StatusCode::CONFLICT, "nothing_calculated")
        );
    }

    #[test]
    fn zero_deliverable_payslips_is_refused_with_its_own_code() {
        let refusal = RestError::from_lifecycle(lifecycle::LifecycleError::NoDeliverablePayslips);
        assert_eq!(
            (refusal.status, refusal.code),
            (StatusCode::CONFLICT, "no_deliverable_payslips")
        );
    }

    #[test]
    fn an_approval_refused_in_the_write_for_a_step_up_asks_for_one_as_the_request_path_does() {
        let refusal = RestError::from_lifecycle(lifecycle::LifecycleError::StepUpRequired);
        assert_eq!(
            (refusal.status, refusal.code),
            (
                StatusCode::PRECONDITION_REQUIRED,
                "passkey_step_up_required"
            )
        );
    }
}
