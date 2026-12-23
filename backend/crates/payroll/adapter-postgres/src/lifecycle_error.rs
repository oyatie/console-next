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
    /// The base period ends in another year than the attribution month: employee premiums
    /// (period end) and employer premiums (attribution month) would read two years' rates.
    #[error(
        "ASSESSMENT_YEAR_SPLIT: the base period ends {period_end} but the attribution month is \
         {attribution_month}. Employee premiums are assessed on the period end and employer \
         premiums on the attribution month, so this run would mix two years' rates. Set the pay \
         group's base_period to end in the attribution month: start_day FIRST with month_offset 0, \
         or a start_day from 2 to 28 with month_offset -1. The setting applies to runs created \
         after the change; this run keeps its period."
    )]
    AssessmentYearSplit {
        period_end: time::Date,
        attribution_month: String,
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
            Self::SourceRefused { refusal, .. } => KernelError { message, ..refusal },
            Self::AssessmentYearSplit { .. } => {
                KernelError::validation(message).with_code("assessment_year_split")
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
