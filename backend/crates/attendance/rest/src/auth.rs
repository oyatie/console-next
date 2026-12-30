//! The signed principal of an attendance request (moved out of lib.rs).

use axum::http::{HeaderMap, StatusCode};
use console_attendance_adapter_postgres::AttendanceStoreError;
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use console_platform_request_context::{RequestContextError, resolve_principal};
use time::Date;
use uuid::Uuid;

use crate::{AttendanceRestState, EXCEPTION_MANAGE, RaiseBody, RestError};
use crate::{parse_date, require_for_branch};

pub(crate) async fn principal(
    state: &AttendanceRestState,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let verifier = state.jwt.as_ref().ok_or_else(|| {
        RestError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "JWT verification is not configured",
        )
    })?;
    resolve_principal(verifier, state.store.pool(), headers)
        .await
        .map_err(|e| match e {
            RequestContextError::MissingBearer
            | RequestContextError::InvalidToken
            | RequestContextError::InvalidClaim(_) => RestError::new(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "missing or invalid bearer token",
            ),
            RequestContextError::WrongTokenTier | RequestContextError::AccessScope(_) => {
                RestError::kernel(KernelError::forbidden(
                    "token is not authorized for attendance",
                ))
            }
            RequestContextError::VerifierUnavailable => RestError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "JWT verification is not configured",
            ),
            _ => RestError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "request principal could not be resolved",
            ),
        })
}

/// The branch and the day of an issue its caller may raise there: left out, the branch is that of
/// the workplace the person had that day. One they may not raise at answers like none: which it
/// was is not told.
pub(crate) async fn raised_at(
    state: &AttendanceRestState,
    p: &Principal,
    body: &RaiseBody,
) -> Result<(Uuid, Date), RestError> {
    let day = parse_date(&body.work_date, "workDate")?;
    if let Some(named) = body.branch_id {
        require_for_branch(p, EXCEPTION_MANAGE, Some(named))?;
        return Ok((named, day));
    }
    let own = state
        .store
        .branch_on(*p.org_id.as_uuid(), body.employee_id, day)
        .await
        .map_err(|e| RestError::store(e.into()))?
        .filter(|own| require_for_branch(p, EXCEPTION_MANAGE, Some(*own)).is_ok())
        .ok_or_else(|| RestError::store(AttendanceStoreError::NotFound))?;
    Ok((own, day))
}

pub(crate) fn idempotency(headers: &HeaderMap) -> Result<String, RestError> {
    headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .ok_or_else(|| {
            RestError::kernel(KernelError::validation(
                "Idempotency-Key header is required",
            ))
        })
}
