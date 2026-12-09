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
    #[error("close is blocked")]
    CloseBlocked,
    #[error("self-close requires a distinct second authorized attester")]
    SecondPersonRequired,
    #[error("sole authorized close-holder requires a fresh passkey step-up receipt")]
    SoleHolderStepUpRequired,
    #[error("passkey step-up receipt is invalid, expired, or already used")]
    SoleHolderStepUpInvalid,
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
