// SPDX-License-Identifier: LicenseRef-Proprietary
//! The signed-in person's own month; no grant needed beyond a linked account.

use axum::{Json, extract::State, http::HeaderMap};
use console_attendance_application::own_month::OwnAttendanceMonth;
use serde::Deserialize;

use crate::self_service::self_scope;
use crate::{AttendanceQuery, AttendanceRestState, RestError, principal, record_read};

pub const PATH: &str = "/api/v1/attendance/me/month";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnMonthQuery {
    month: String,
}

pub(super) async fn read(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    AttendanceQuery(query): AttendanceQuery<OwnMonthQuery>,
) -> Result<Json<OwnAttendanceMonth>, RestError> {
    let principal = principal(&state, &headers).await?;
    record_read("me_month");
    let month = state
        .store
        .own_month(self_scope(&principal), query.month)
        .await
        .map_err(RestError::store)?;
    let subjects: Vec<_> = month
        .employee_id
        .filter(|_| !month.days.is_empty())
        .into_iter()
        .collect();
    crate::audit::read(
        &state,
        &principal,
        "attendance.own_month_read",
        "query".to_owned(),
        &subjects,
        subjects.first().copied(),
    )
    .await?;
    Ok(Json(month))
}
