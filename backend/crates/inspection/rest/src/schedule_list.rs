// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct ListSchedulesRequest {
    due_start: String,
    due_end: String,
    /// Page size. Optional; the adapter clamps to `1..=500` and a missing value
    /// defaults below, so older clients that omit it still get a bounded page.
    limit: Option<i64>,
    /// Zero-based row offset for offset pagination. Optional, defaults to 0.
    offset: Option<i64>,
    #[serde(default)]
    include_cancelled: bool,
}

/// Default schedule page size when the client omits `limit`. Generous enough
/// that a typical month's roster fits in one page, but still bounded.
const DEFAULT_SCHEDULE_LIMIT: i64 = 200;

pub(super) async fn list_schedules(
    State(state): State<InspectionRestState>,
    headers: HeaderMap,
    Query(query): Query<ListSchedulesRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    // LIST gate: the page spans the caller's whole `branch_scope`, which
    // `list_due_schedules` filters on below, so there is no single resource
    // branch. The row-level sites (`create_schedule` / `complete_round`) pass the
    // real `regular_inspection_schedules.branch_id` and are unchanged.
    console_platform_authz::permit_capability(&principal, Feature::InspectionScheduleManage)
        .map_err(RestError::from_kernel)?;
    let offset = query.offset.unwrap_or(0);
    if offset < 0 {
        return Err(RestError::from_kernel(KernelError::validation(
            "offset must be non-negative",
        )));
    }
    let page = state
        .store
        .list_due_schedules(ListInspectionSchedulesQuery {
            branch_scope: principal.session_branches().into(),
            include_cancelled: query.include_cancelled,
            due_start: parse_date(&query.due_start)?,
            due_end: parse_date(&query.due_end)?,
            limit: query.limit.unwrap_or(DEFAULT_SCHEDULE_LIMIT),
            offset,
        })
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(page))
}

pub(super) async fn list_my_schedules(
    State(state): State<InspectionRestState>,
    headers: HeaderMap,
    Query(query): Query<ListSchedulesRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    console_platform_authz::permit_capability(&principal, Feature::InspectionRoundComplete)
        .map_err(RestError::from_kernel)?;
    let offset = query.offset.unwrap_or(0);
    if offset < 0 {
        return Err(RestError::from_kernel(KernelError::validation(
            "offset must be non-negative",
        )));
    }
    let page = state
        .store
        .list_my_due_schedules(ListMyInspectionSchedulesQuery {
            branch_scope: principal.session_branches().into(),
            include_cancelled: query.include_cancelled,
            mechanic_id: principal.user_id,
            due_start: parse_date(&query.due_start)?,
            due_end: parse_date(&query.due_end)?,
            limit: query.limit.unwrap_or(DEFAULT_SCHEDULE_LIMIT),
            offset,
        })
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(page))
}

fn parse_date(raw: &str) -> Result<Date, RestError> {
    let format = format_description!("[year]-[month]-[day]");
    Date::parse(raw, &format).map_err(|_| RestError::bad_request("date must use YYYY-MM-DD"))
}
