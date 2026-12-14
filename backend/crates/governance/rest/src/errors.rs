// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use console_governance_adapter_postgres::PgGovernanceError;
use console_kernel_core::{ErrorKind, KernelError};
use console_platform_db::DbError;
use serde::Serialize;

#[derive(Debug)]
pub(crate) struct RestError {
    status: StatusCode,
    kind: ErrorKind,
    message: String,
}

impl RestError {
    pub(crate) fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            kind: ErrorKind::Forbidden,
            message: message.into(),
        }
    }

    pub(crate) fn unavailable(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            kind: ErrorKind::Internal,
            message: message.into(),
        }
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            kind: ErrorKind::Internal,
            message: message.into(),
        }
    }

    pub(crate) fn from_kernel(error: KernelError) -> Self {
        Self {
            status: status_for_error_kind(error.kind),
            kind: error.kind,
            message: error.message,
        }
    }

    pub(crate) fn from_store(error: PgGovernanceError) -> Self {
        match error {
            PgGovernanceError::Domain(error) => Self::from_kernel(error),
            PgGovernanceError::Db(error) => Self::from_db(error),
        }
    }

    fn from_db(error: DbError) -> Self {
        match error {
            DbError::Unavailable(err) => {
                tracing::warn!(error = %err, "governance database unavailable");
                Self::unavailable("governance database unavailable")
            }
            DbError::Sqlx(sqlx::Error::RowNotFound) => {
                Self::from_kernel(KernelError::not_found("row was not found"))
            }
            DbError::Sqlx(sqlx::Error::Database(err))
                if err.code().is_some_and(|code| code == "23505") =>
            {
                // Never leak the constraint name (OWASP A05); log server-side.
                tracing::error!(error = %err, "governance unique-constraint violation");
                Self::from_kernel(KernelError::conflict("resource already exists"))
            }
            DbError::Sqlx(sqlx::Error::Database(err))
                if err.code().is_some_and(|code| code == "23514") =>
            {
                // A CHECK violation (e.g. self-approval) — stable generic message.
                tracing::error!(error = %err, "governance check-constraint violation");
                Self::from_kernel(KernelError::forbidden(
                    "operation violates a governance rule",
                ))
            }
            DbError::Sqlx(err) => {
                tracing::error!(error = %err, "database error");
                Self::internal("internal server error")
            }
            DbError::Serialize(err) => {
                tracing::error!(error = %err, "serialization error");
                Self::internal("internal server error")
            }
            DbError::CodeIssuance(err) => {
                tracing::error!(error = %err, "object-code issuance error");
                Self::internal("internal server error")
            }
        }
    }

    fn code(&self) -> &'static str {
        self.kind.code()
    }
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: ErrorPayload,
}

#[derive(Debug, Serialize)]
struct ErrorPayload {
    code: &'static str,
    message: String,
}

impl IntoResponse for RestError {
    fn into_response(self) -> Response {
        let code = self.code();
        (
            self.status,
            Json(ErrorBody {
                error: ErrorPayload {
                    code,
                    message: self.message,
                },
            }),
        )
            .into_response()
    }
}

fn status_for_error_kind(kind: ErrorKind) -> StatusCode {
    StatusCode::from_u16(kind.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
}
