// SPDX-License-Identifier: LicenseRef-Proprietary
//! Admin authorization helper for Cedar Policy Studio REST handlers.

use axum::Json;
use axum::extract::Extension;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use console_kernel_core::{ErrorKind, KernelError};
use console_platform_authz::Principal;
use console_platform_authz::access::{
    AccessSlice, Domain, Level, NodePath, action_group, load_access_subject,
};
use console_platform_db::DbError;
use serde::Serialize;
use time::OffsetDateTime;

use crate::{
    CedarPolicyRestState, DecisionLogEntry, PgCedarError, check_legacy_role_manage,
    rest_error_from_request_context,
};
use console_platform_authz::cedar_pbac::authoring::{SimRequest, SimulationOutcome};

#[derive(Debug)]
pub(crate) struct RestError {
    code: Option<&'static str>,
    status: StatusCode,
    kind: ErrorKind,
    message: String,
}

impl RestError {
    pub(crate) fn unavailable(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: None,
            kind: ErrorKind::Internal,
            message: message.into(),
        }
    }

    pub(crate) fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: None,
            kind: ErrorKind::Forbidden,
            message: message.into(),
        }
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: None,
            kind: ErrorKind::Internal,
            message: message.into(),
        }
    }

    pub(crate) fn from_kernel(error: KernelError) -> Self {
        Self {
            status: status_for_error_kind(error.kind),
            code: error.code,
            kind: error.kind,
            message: error.message,
        }
    }

    pub(crate) fn from_store(error: PgCedarError) -> Self {
        match error {
            PgCedarError::Domain(error) => Self::from_kernel(error),
            PgCedarError::Db(error) => Self::from_db(error),
            // A missing command pool is a deployment fault, not a client fault.
            // 500 would be indistinguishable from a real database error.
            PgCedarError::CommandUnavailable => {
                Self::unavailable("cedar policy command database is not configured or unavailable")
            }
        }
    }

    fn from_db(error: DbError) -> Self {
        match error {
            DbError::Unavailable(err) => {
                tracing::warn!(error = %err, "cedar policy database unavailable");
                Self::unavailable("cedar policy database unavailable")
            }
            DbError::Sqlx(sqlx::Error::RowNotFound) => {
                Self::from_kernel(KernelError::not_found("row was not found"))
            }
            DbError::Sqlx(sqlx::Error::Database(err))
                if err.code().is_some_and(|code| code == "23505") =>
            {
                tracing::error!(error = %err, "cedar policy unique-constraint violation");
                Self::from_kernel(KernelError::conflict("resource already exists"))
            }
            DbError::Sqlx(sqlx::Error::Database(err))
                if err.code().is_some_and(|code| code == "23514") =>
            {
                tracing::error!(error = %err, "cedar policy check-constraint violation");
                Self::from_kernel(KernelError::forbidden("operation violates a policy rule"))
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

    pub(crate) fn code(&self) -> &'static str {
        self.code.unwrap_or(self.kind.code())
    }
}

pub(crate) fn status_for_error_kind(kind: ErrorKind) -> StatusCode {
    StatusCode::from_u16(kind.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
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

enum AuthSubjectLoadError {
    Db,
    Kernel(KernelError),
}

impl From<DbError> for AuthSubjectLoadError {
    fn from(_: DbError) -> Self {
        Self::Db
    }
}

pub(crate) async fn authorize_admin(
    state: &CedarPolicyRestState,
    principal: Option<Extension<Principal>>,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let principal = match principal {
        Some(Extension(principal)) => principal,
        None => {
            let verifier = state.jwt_verifier.as_ref().ok_or_else(|| {
                RestError::unavailable("JWT verification is not configured for policy API")
            })?;
            console_platform_request_context::resolve_principal(
                verifier,
                state.store.pool(),
                headers,
            )
            .await
            .map_err(rest_error_from_request_context)?
        }
    };
    let legacy = check_legacy_role_manage(&principal);
    if legacy.is_ok() {
        return Ok(principal);
    }
    let org = principal.org_id;
    let user_uuid = *principal.user_id.as_uuid();
    let holds_tenant_access_edit =
        console_platform_db::with_org_conn::<_, _, AuthSubjectLoadError>(
            state.store.pool(),
            org,
            move |tx| {
                Box::pin(async move {
                    let subject =
                        load_access_subject(tx, org, user_uuid, OffsetDateTime::now_utc())
                            .await
                            .map_err(AuthSubjectLoadError::Kernel)?;
                    let ok = AccessSlice::compile(&subject).ok().is_some_and(|slice| {
                        slice
                            .allows(
                                &action_group(Domain::Access, Level::Edit),
                                &NodePath::tenant(org),
                            )
                            .unwrap_or(false)
                    });
                    Ok(ok)
                })
            },
        )
        .await
        .map_err(|err| match err {
            AuthSubjectLoadError::Db => RestError::internal("internal server error"),
            AuthSubjectLoadError::Kernel(k) => RestError::from_kernel(k),
        })?;
    if holds_tenant_access_edit {
        return Ok(principal);
    }
    legacy.map_err(RestError::from_kernel)?;
    Ok(principal)
}

/// Project a computed decision into a durable feed entry.
pub(crate) fn decision_entry(
    request: &SimRequest,
    outcome: &SimulationOutcome,
) -> DecisionLogEntry {
    DecisionLogEntry {
        subject_ref: request.subject.user_id.clone(),
        action: request.action.clone(),
        resource_type: request.resource.resource_type.clone(),
        resource_id: request.resource.resource_id.clone(),
        effect: if outcome.effect.is_allow() {
            "allow"
        } else {
            "deny"
        }
        .to_owned(),
        determining_policies: outcome.determining_policies.clone(),
        reason: outcome.reason.clone(),
    }
}
