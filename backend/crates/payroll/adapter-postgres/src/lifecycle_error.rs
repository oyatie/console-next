// SPDX-License-Identifier: LicenseRef-Proprietary
use super::ClosePreflight;
use console_kernel_core::KernelError;
use console_platform_db::DbError;

#[derive(Debug, thiserror::Error)]
pub enum LifecycleError {
    /// Not found or other-org (RLS-indistinguishable).
    #[error("payroll run not found")]
    NotFound,
    #[error("attendance close preflight is blocked")]
    PreflightBlocked(ClosePreflight),
    #[error("{0}")]
    InvalidState(String),
    #[error("{0} exceptions are still open")]
    ExceptionsOpen(i64),
    /// Every line is blocked: there is no pay to approve, schedule or attest as paid.
    #[error("no line of this run has a calculation, so there is nothing to submit")]
    NothingCalculated,
    #[error("the decider must not be the submitter (separation of duties)")]
    SodViolation,
    #[error("payroll decisions require bound natural persons")]
    IdentityUnbound,
    #[error("exception is already resolved")]
    AlreadyResolved,
    #[error("{0}")]
    InvalidTransition(String),
    #[error("professional validation record refused: {0}")]
    LegalGate(String),
    #[error("no deliverable calculated payslip lines with linked recipients remain")]
    NoDeliverablePayslips,
    #[error("payroll run changed after it was read")]
    StaleVersion,
    #[error("{0}")]
    ApprovalHeadUnresolved(String),
    /// The tenant approves payroll runs only with a fresh passkey step-up, and none was verified.
    #[error("approval requires a fresh passkey step-up")]
    StepUpRequired,
    #[error("{0}")]
    ApprovalDelegationSodViolation(String),
    #[error("{0}")]
    Validation(String),
    /// A domain refusal that answers with its own stable code.
    #[error("{}", .0.message)]
    Refused(KernelError),
    /// The refusal of one employee's payroll source, so an upload of many says whose to correct.
    #[error("payroll source refused for employee {employee_id}: {}", .refusal.message)]
    SourceRefused {
        employee_id: uuid::Uuid,
        employee_display_name: String,
        refusal: KernelError,
    },
    /// The record of these people contradicts the reason given for taking no pension.
    #[error("{}: {}", .refusal.message, .names.join(", "))]
    NotUninsured {
        names: Vec<String>,
        /// The monthly income from which they are insured, where that is what contradicts it.
        insured_from_won: Option<i64>,
        refusal: KernelError,
    },
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for LifecycleError {
    fn from(value: sqlx::Error) -> Self {
        Self::Db(DbError::from(value))
    }
}

impl From<KernelError> for LifecycleError {
    fn from(value: KernelError) -> Self {
        Self::Validation(value.message)
    }
}

/// Map lifecycle failures onto [`KernelError`] kinds that match the REST
/// `from_lifecycle` status surface (404 / 422 / 409 / 500) and the CanonicalPort
/// PayRun path (`pay_run::lifecycle_into_kernel_error`). Store/REST callers that
/// convert via [`crate::PgPayrollError`] must not flatten Validation / Conflict /
/// InvalidTransition arms to `Internal` (5xx).
impl LifecycleError {
    #[must_use]
    pub fn into_kernel_error(self) -> KernelError {
        let message = self.to_string();
        match self {
            Self::IdentityUnbound => {
                KernelError::forbidden(message).with_code("payroll.refuse.identity_unbound")
            }
            Self::SodViolation => KernelError::conflict(message).with_code("sod_violation"),
            Self::NothingCalculated => {
                KernelError::conflict(message).with_code("nothing_calculated")
            }
            Self::NoDeliverablePayslips => {
                KernelError::conflict(message).with_code("no_deliverable_payslips")
            }
            Self::StaleVersion => KernelError::conflict(message).with_code("stale_version"),
            Self::ApprovalHeadUnresolved(_) => {
                KernelError::conflict(message).with_code("approval_head_unresolved")
            }
            Self::StepUpRequired => {
                KernelError::validation(message).with_code("passkey_step_up_required")
            }
            Self::ApprovalDelegationSodViolation(_) => {
                KernelError::conflict(message).with_code("approval_delegation_sod_violation")
            }
            Self::NotFound => KernelError::not_found("run not found"),
            Self::Validation(_) => KernelError::validation(message),
            Self::Refused(err) => err,
            Self::SourceRefused { refusal, .. } | Self::NotUninsured { refusal, .. } => {
                KernelError { message, ..refusal }
            }
            Self::InvalidTransition(_) => KernelError::invalid_transition(message),
            Self::InvalidState(_)
            | Self::PreflightBlocked(_)
            | Self::ExceptionsOpen(_)
            | Self::AlreadyResolved
            | Self::LegalGate(_) => KernelError::conflict(message),
            Self::Db(_) => KernelError::internal(message),
        }
    }
}

impl From<LifecycleError> for crate::PgPayrollError {
    fn from(value: LifecycleError) -> Self {
        match value {
            // Preserve Db so `PgPayrollError::kind` can still distinguish
            // sqlx RowNotFound from other DB failures.
            LifecycleError::Db(err) => Self::Db(err),
            other => Self::Domain(other.into_kernel_error()),
        }
    }
}
