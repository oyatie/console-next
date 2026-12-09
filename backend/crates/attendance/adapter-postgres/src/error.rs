// SPDX-License-Identifier: LicenseRef-Proprietary
use console_attendance_application as app;
use console_platform_db::DbError;

#[derive(Debug, thiserror::Error)]
pub enum AttendanceStoreError {
    #[error(transparent)]
    Schedule(#[from] crate::ScheduleStoreError),
    #[error(transparent)]
    Application(#[from] app::AttendanceApplicationError),
    #[error(transparent)]
    Database(#[from] DbError),
    #[error(transparent)]
    Sql(#[from] sqlx::Error),
    #[error("not found")]
    NotFound,
    #[error("conflict")]
    Conflict,
    #[error("weekly policy read unavailable")]
    WeeklyPolicyUnavailable,
    #[error("close check source unavailable")]
    CloseSourceUnavailable(#[source] sqlx::Error),
    #[error("close-holder authorization unavailable: {0}")]
    AuthzUnavailable(String),
    #[error("close is blocked")]
    CloseBlocked,
    #[error("self-close requires a valid second-person close attestation")]
    SecondPersonRequired,
    #[error("sole authorized close-holder requires a bound passkey step-up assertion")]
    SoleHolderStepUpRequired,
    #[error("passkey step-up binding does not match this month close")]
    SoleHolderStepUpBindingMismatch,
    #[error("passkey step-up verification failed or was already consumed")]
    SoleHolderStepUpInvalid,
    #[error("passkey step-up service is unavailable")]
    StepUpUnavailable,
    #[error("invalid close month")]
    InvalidCloseMonth,
}

pub(crate) fn eligibility_guard_conflict(error: sqlx::Error) -> AttendanceStoreError {
    if let sqlx::Error::Database(database) = &error
        && database.code().as_deref() == Some("23514")
        && database.message() == "attendance_substitutions_worker_eligibility_guard"
    {
        return AttendanceStoreError::Conflict;
    }
    AttendanceStoreError::Sql(error)
}

pub(crate) fn map_close_insert_error(error: sqlx::Error) -> AttendanceStoreError {
    if let sqlx::Error::Database(database) = &error
        && database.code().as_deref() == Some("23505")
    {
        return match database.constraint() {
            Some("attendance_month_closes_step_up_receipt_uniq") => {
                AttendanceStoreError::SoleHolderStepUpInvalid
            }
            Some("attendance_month_closes_second_attestation_uniq") => {
                AttendanceStoreError::SecondPersonRequired
            }
            _ => AttendanceStoreError::Conflict,
        };
    }
    AttendanceStoreError::Sql(error)
}
