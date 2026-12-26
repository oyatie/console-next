// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{ErrorKind, KernelError};

use crate::PgLeaveError;

pub(super) fn error_kind(err: &PgLeaveError) -> ErrorKind {
    match err {
        PgLeaveError::Domain(err) => err.kind,
        PgLeaveError::MissingHomeBranch
        | PgLeaveError::OverlappingRequest
        | PgLeaveError::PeriodClosed
        | PgLeaveError::ChargeReviewRequired(_)
        | PgLeaveError::ConcurrentModification => ErrorKind::Conflict,
        PgLeaveError::CommandUnavailable => ErrorKind::Internal,
        PgLeaveError::Db(error) => error.kind(),
    }
}

pub(super) fn into_kernel(value: PgLeaveError) -> KernelError {
    match value {
        PgLeaveError::Domain(err) => err,
        PgLeaveError::Db(err) => KernelError::internal(format!("{err:?}")),
        PgLeaveError::MissingHomeBranch => {
            KernelError::conflict("active employee has no explicit home branch")
                .with_code("leave_home_branch_review_required")
        }
        PgLeaveError::OverlappingRequest => KernelError::conflict(
            "leave request overlaps an existing pending or approved leave request",
        )
        .with_code("leave_overlapping_request"),
        PgLeaveError::PeriodClosed => {
            KernelError::conflict("leave request covers a closed attendance or payroll period")
                .with_code("leave_period_closed")
        }
        PgLeaveError::ChargeReviewRequired(_) => {
            KernelError::conflict("leave charge requires review before approval")
                .with_code("leave_calendar_review_required")
        }
        PgLeaveError::ConcurrentModification => {
            KernelError::conflict("leave request version changed concurrently")
                .with_code("leave_concurrent_modification")
        }
        PgLeaveError::CommandUnavailable => {
            KernelError::internal("leave command database capability is unavailable")
                .with_code("leave_command_unavailable")
        }
    }
}
