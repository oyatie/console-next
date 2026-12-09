// SPDX-License-Identifier: LicenseRef-Proprietary
//! Month close preflight, preventive 2nd-person close confirmation, and
//! post-close amendments for the Attendance REST boundary.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use console_attendance_application::{AmendClose, CloseMonth, ClosePreflightRead, MonthCloseRead};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::{
    AttendanceRestState, CLOSE, RestError, idempotency, principal, require_for_branch,
    require_resource_branch, scope,
};

#[derive(Serialize)]
pub(crate) struct CloseCheckDto {
    pub(crate) key: String,
    pub(crate) ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) warn: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct CloseAmendmentDto {
    pub(crate) id: String,
    pub(crate) reason: String,
    pub(crate) actor: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct MonthCloseDto {
    pub(crate) id: String,
    pub(crate) month: String,
    pub(crate) branch_scope: String,
    pub(crate) checks: Vec<CloseCheckDto>,
    pub(crate) attested_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) attested_at: OffsetDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) period_lock_id: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) closed_at: OffsetDateTime,
    pub(crate) amendments: Vec<CloseAmendmentDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) second_attester_user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) close_guard_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) step_up_receipt_id: Option<String>,
}

impl From<console_attendance_application::CloseAmendmentRead> for CloseAmendmentDto {
    fn from(value: console_attendance_application::CloseAmendmentRead) -> Self {
        Self {
            id: value.id.to_string(),
            reason: value.reason,
            actor: value.actor.to_string(),
            created_at: value.created_at.to_offset(UtcOffset::UTC),
        }
    }
}

impl From<MonthCloseRead> for MonthCloseDto {
    fn from(v: MonthCloseRead) -> Self {
        Self {
            id: v.id.to_string(),
            month: v.month.to_string(),
            branch_scope: v
                .branch_id
                .map(|i| i.to_string())
                .unwrap_or_else(|| "org".into()),
            checks: v
                .checks
                .into_iter()
                .map(|c| CloseCheckDto {
                    key: c.key,
                    ok: c.ok,
                    warn: c.warn,
                    note: c.note,
                })
                .collect(),
            attested_by: v.attested_by.to_string(),
            attested_at: v.attested_at.to_offset(UtcOffset::UTC),
            period_lock_id: v.period_lock_id.map(|i| i.to_string()),
            closed_at: v.closed_at.to_offset(UtcOffset::UTC),
            amendments: v
                .amendments
                .into_iter()
                .map(CloseAmendmentDto::from)
                .collect(),
            second_attester_user_id: v.second_attester_user_id.map(|i| i.to_string()),
            close_guard_mode: v.close_guard_mode,
            step_up_receipt_id: v.step_up_receipt_id.map(|i| i.to_string()),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct ClosePreflightDto {
    pub(crate) month: String,
    pub(crate) branch_scope: String,
    pub(crate) checks: Vec<CloseCheckDto>,
    pub(crate) can_close: bool,
    pub(crate) self_prepared: bool,
    pub(crate) other_close_holders: i64,
    pub(crate) second_person_required: bool,
    pub(crate) sole_holder_step_up_required: bool,
}

impl From<ClosePreflightRead> for ClosePreflightDto {
    fn from(v: ClosePreflightRead) -> Self {
        Self {
            month: v.month.to_string(),
            branch_scope: v
                .branch_id
                .map(|i| i.to_string())
                .unwrap_or_else(|| "org".into()),
            checks: v
                .checks
                .into_iter()
                .map(|c| CloseCheckDto {
                    key: c.key,
                    ok: c.ok,
                    warn: c.warn,
                    note: c.note,
                })
                .collect(),
            can_close: v.can_close,
            self_prepared: v.self_prepared,
            other_close_holders: v.other_close_holders,
            second_person_required: v.second_person_required,
            sole_holder_step_up_required: v.sole_holder_step_up_required,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct MonthCloseItemDto {
    pub(crate) branch_scope: String,
    pub(crate) closed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) close: Option<MonthCloseDto>,
    pub(crate) open_exceptions: i64,
    pub(crate) pending_leave: i64,
}

#[derive(Serialize)]
pub(crate) struct MonthCloseBoardDto {
    pub(crate) month: String,
    pub(crate) items: Vec<MonthCloseItemDto>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CloseBody {
    pub(crate) month: String,
    pub(crate) branch_scope: Option<Uuid>,
    pub(crate) attest: Option<bool>,
    #[serde(default)]
    pub(crate) second_attester_user_id: Option<Uuid>,
    #[serde(default)]
    pub(crate) step_up_receipt_id: Option<Uuid>,
}

pub(crate) async fn close_preflight(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Json(body): Json<CloseBody>,
) -> Result<Json<ClosePreflightDto>, RestError> {
    let CloseBody {
        month,
        branch_scope,
        second_attester_user_id,
        step_up_receipt_id,
        ..
    } = body;
    let p = principal(&state, &headers).await?;
    require_for_branch(&p, CLOSE, branch_scope)?;
    let checks = state
        .store
        .close_checks(
            &scope(&p),
            &CloseMonth {
                month,
                branch_scope,
                attest: false,
                second_attester_user_id,
                step_up_receipt_id,
            },
        )
        .await
        .map_err(RestError::store)?;
    Ok(Json(ClosePreflightDto::from(checks)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AmendCloseBody {
    reason: String,
    detail: String,
    #[serde(default)]
    r#ref: Option<String>,
}

pub(crate) async fn amend_close(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    axum::extract::Path(close_id): axum::extract::Path<Uuid>,
    Json(body): Json<AmendCloseBody>,
) -> Result<Json<CloseAmendmentDto>, RestError> {
    let p = principal(&state, &headers).await?;
    let branch = state
        .store
        .close_branch(*p.org_id.as_uuid(), close_id)
        .await
        .map_err(RestError::store)?
        .ok_or_else(|| {
            RestError::new(StatusCode::NOT_FOUND, "not_found", "resource was not found")
        })?;
    require_resource_branch(&p, CLOSE, branch)?;
    state
        .store
        .amend_close(
            &scope(&p),
            AmendClose {
                close_id,
                reason: body.reason,
                detail: body.detail,
                reference: body.r#ref,
                idempotency_key: idempotency(&headers)?,
            },
        )
        .await
        .map(CloseAmendmentDto::from)
        .map(Json)
        .map_err(RestError::store)
}

pub(crate) async fn close_month(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Json(body): Json<CloseBody>,
) -> Result<(StatusCode, Json<MonthCloseDto>), RestError> {
    let CloseBody {
        month,
        branch_scope,
        attest,
        second_attester_user_id,
        step_up_receipt_id,
    } = body;
    let p = principal(&state, &headers).await?;
    require_for_branch(&p, CLOSE, branch_scope)?;
    let v = state
        .store
        .close_month(
            &scope(&p),
            CloseMonth {
                month,
                branch_scope,
                attest: attest.unwrap_or(false),
                second_attester_user_id,
                step_up_receipt_id,
            },
        )
        .await
        .map_err(RestError::store)?;
    Ok((StatusCode::CREATED, Json(MonthCloseDto::from(v))))
}
