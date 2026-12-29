// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use console_attendance_application::overtime::{
    DeclaredOvertimeDecisionInput, OvertimeDaysInput, OvertimeDaysReceipt, OvertimeDecisionInput,
    OvertimeRegister,
};
use console_platform_authz::Feature;
use serde::Deserialize;
use uuid::Uuid;

use crate::records::{access, read_scope};
use crate::{
    AttendanceQuery, AttendanceRestState, RestError, audit, idempotency, parse_date, principal,
};

pub const PATH: &str = "/api/v1/attendance/people/{employee_id}/overtime-decisions";

pub const DECLARED_PATH: &str =
    "/api/v1/attendance/people/{employee_id}/declared-overtime-decisions";

pub const DAYS_PATH: &str = "/api/v1/attendance/overtime-decisions";

pub(crate) fn router() -> Router<AttendanceRestState> {
    Router::new()
        .route(PATH, get(list).post(decide))
        .route(DECLARED_PATH, post(decide_declared))
        .route(DAYS_PATH, post(decide_days))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DayQuery {
    work_date: String,
}

async fn list(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Path(employee): Path<Uuid>,
    AttendanceQuery(query): AttendanceQuery<DayQuery>,
) -> Result<Json<OvertimeRegister>, RestError> {
    let p = principal(&state, &headers).await?;
    let date = parse_date(&query.work_date, "work_date")?;
    let rows = state
        .store
        .overtime_decisions(
            &read_scope(&p),
            employee,
            date,
            access::load!(
                p.org_id,
                *p.user_id.as_uuid(),
                Feature::AttendanceOvertimeDecide
            ),
        )
        .await
        .map_err(RestError::schedule)?;
    let actors: Vec<_> = rows.decisions.iter().map(|row| row.recorded_by).collect();
    audit::read_record(
        &state,
        &p,
        console_platform_request_context::audit_context::access_log::AccessRecord {
            action: "attendance.overtime.read",
            target_type: "employee",
            target_id: employee.to_string(),
            subject_ids: &[employee],
            reader_subject: None,
            details: serde_json::json!({}),
        },
        &actors,
    )
    .await?;
    Ok(Json(rows))
}

async fn decide(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Path(employee): Path<Uuid>,
    Json(input): Json<OvertimeDecisionInput>,
) -> Result<(StatusCode, Json<Uuid>), RestError> {
    let p = principal(&state, &headers).await?;
    let (id, fresh) = state
        .store
        .decide_overtime(
            &read_scope(&p),
            employee,
            &idempotency(&headers)?,
            input,
            access::load!(
                p.org_id,
                *p.user_id.as_uuid(),
                Feature::AttendanceOvertimeDecide
            ),
        )
        .await
        .map_err(RestError::schedule)?;
    Ok((
        if fresh {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(id),
    ))
}

async fn decide_declared(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Path(employee): Path<Uuid>,
    Json(input): Json<DeclaredOvertimeDecisionInput>,
) -> Result<(StatusCode, Json<Uuid>), RestError> {
    let p = principal(&state, &headers).await?;
    let (id, fresh) = state
        .store
        .decide_declared_overtime(
            &read_scope(&p),
            employee,
            &idempotency(&headers)?,
            input,
            access::load!(
                p.org_id,
                *p.user_id.as_uuid(),
                Feature::AttendanceOvertimeDecide
            ),
        )
        .await
        .map_err(RestError::schedule)?;
    Ok((
        if fresh {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(id),
    ))
}

async fn decide_days(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Json(input): Json<OvertimeDaysInput>,
) -> Result<Json<OvertimeDaysReceipt>, RestError> {
    let p = principal(&state, &headers).await?;
    let receipt = state
        .store
        .decide_overtime_days(
            &read_scope(&p),
            &idempotency(&headers)?,
            input,
            access::load!(
                p.org_id,
                *p.user_id.as_uuid(),
                Feature::AttendanceOvertimeDecide
            ),
        )
        .await
        .map_err(RestError::schedule)?;
    Ok(Json(receipt))
}
