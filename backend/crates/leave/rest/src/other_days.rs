// SPDX-License-Identifier: LicenseRef-Proprietary
//! Another day for leave that still waits: what a chosen first day would come to, the approver's one
//! question, and the applicant's two answers to it.
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use console_kernel_core::{Date, LeaveRequestId, TraceContext};
use console_leave_adapter_postgres::decisions::other_days::{
    AskOtherDaysCommand, MoveLeaveRequestCommand,
};
use console_leave_domain::{LeaveDecision, validate_decision_comment};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::self_service::parse_iso_date;
use crate::{LeaveRestState, RestError, principal_from_headers};

pub const LEAVE_OTHER_DAYS_V2_PATH_TEMPLATE: &str = "/api/v2/leave/requests/{id}/other-days";
pub const LEAVE_KEEP_DAYS_V2_PATH_TEMPLATE: &str = "/api/v2/leave/requests/{id}/keep-days";
pub const LEAVE_MOVE_V2_PATH_TEMPLATE: &str = "/api/v2/leave/requests/{id}/move";

pub(crate) fn routes() -> Router<LeaveRestState> {
    Router::new()
        .route(
            LEAVE_OTHER_DAYS_V2_PATH_TEMPLATE,
            get(other_days_end).post(ask),
        )
        .route(LEAVE_KEEP_DAYS_V2_PATH_TEMPLATE, post(keep))
        .route(LEAVE_MOVE_V2_PATH_TEMPLATE, post(move_request))
}

fn days(start: &str, end: &str) -> Result<(Date, Date), RestError> {
    let days = (
        parse_iso_date(start, "start_date")?,
        parse_iso_date(end, "end_date")?,
    );
    if days.1 < days.0 {
        return Err(invalid("end_date must be on or after start_date"));
    }
    Ok(days)
}

fn invalid(message: &'static str) -> RestError {
    RestError::new(StatusCode::UNPROCESSABLE_ENTITY, "validation", message)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Chosen {
    start_date: String,
}

#[derive(Serialize)]
struct LastDay {
    end_date: String,
}

async fn other_days_end(
    State(state): State<LeaveRestState>,
    headers: HeaderMap,
    Path(id): Path<LeaveRequestId>,
    Query(chosen): Query<Chosen>,
) -> Result<impl IntoResponse, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let start = parse_iso_date(&chosen.start_date, "start_date")?;
    let end = state
        .store
        .other_days_end(id, principal.user_id, start)
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(LastDay {
        end_date: end.to_string(),
    }))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AskBody {
    expected_version: i64,
    start_date: Option<String>,
    end_date: Option<String>,
    message: Option<String>,
}

async fn ask(
    State(state): State<LeaveRestState>,
    headers: HeaderMap,
    Path(id): Path<LeaveRequestId>,
    Json(body): Json<AskBody>,
) -> Result<StatusCode, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let suggested = match (&body.start_date, &body.end_date) {
        (Some(start), Some(end)) => Some(days(start, end)?),
        (None, None) => None,
        _ => return Err(invalid("start_date and end_date come together")),
    };
    // The same length as every message on a request.
    let message = validate_decision_comment(LeaveDecision::Approve, body.message.as_deref())
        .map_err(RestError::from_kernel)?;
    state
        .store
        .ask_other_days(AskOtherDaysCommand {
            request_id: id,
            asker: principal.user_id,
            expected_version: body.expected_version,
            suggested,
            message,
            trace: TraceContext::generate(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn keep(
    State(state): State<LeaveRestState>,
    headers: HeaderMap,
    Path(id): Path<LeaveRequestId>,
) -> Result<StatusCode, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    state
        .store
        .keep_days(id, principal.user_id, TraceContext::generate())
        .await
        .map_err(RestError::from_store)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveBody {
    idempotency_key: Uuid,
    start_date: String,
    end_date: String,
}

async fn move_request(
    State(state): State<LeaveRestState>,
    headers: HeaderMap,
    Path(id): Path<LeaveRequestId>,
    Json(body): Json<MoveBody>,
) -> Result<impl IntoResponse, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let filed = state
        .store
        .move_request(MoveLeaveRequestCommand {
            request_id: id,
            requester: principal.user_id,
            days: days(&body.start_date, &body.end_date)?,
            idempotency_key: body.idempotency_key,
            trace: TraceContext::generate(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok((StatusCode::CREATED, Json(filed)))
}
