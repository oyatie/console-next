// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_inspection_application::{
    ChangeInspectionSchedule, InspectionScheduleSummary, RevisedSchedule, ScheduleChange,
};
use console_inspection_domain::InspectionCycle;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChangeRequest {
    #[serde(with = "time::serde::rfc3339")]
    expected_updated_at: OffsetDateTime,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RevisionRequest {
    #[serde(with = "time::serde::rfc3339")]
    expected_updated_at: OffsetDateTime,
    reason: String,
    mechanic_id: UserId,
    cycle: InspectionCycle,
    interval_days: i32,
    #[serde(with = "console_inspection_application::iso_date")]
    due_date: Date,
    note: Option<String>,
}

pub(super) async fn revise(
    State(state): State<InspectionRestState>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
    Json(body): Json<RevisionRequest>,
) -> Result<Json<InspectionScheduleSummary>, RestError> {
    apply(
        state,
        headers,
        id,
        ChangeRequest {
            expected_updated_at: body.expected_updated_at,
            reason: body.reason,
        },
        ScheduleChange::Revise(RevisedSchedule {
            mechanic_id: body.mechanic_id,
            cycle: body.cycle,
            interval_days: body.interval_days,
            due_date: body.due_date,
            note: body.note,
        }),
    )
    .await
}

pub(super) async fn cancel(
    State(state): State<InspectionRestState>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
    Json(body): Json<ChangeRequest>,
) -> Result<Json<InspectionScheduleSummary>, RestError> {
    apply(state, headers, id, body, ScheduleChange::Cancel).await
}

async fn apply(
    state: InspectionRestState,
    headers: HeaderMap,
    id: uuid::Uuid,
    request: ChangeRequest,
    change: ScheduleChange,
) -> Result<Json<InspectionScheduleSummary>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let schedule_id = InspectionScheduleId::from_uuid(id);
    let branch = state
        .store
        .schedule_branch_in_scope(schedule_id, &principal.session_branches())
        .await
        .map_err(RestError::from_store)?;
    console_platform_authz::permit_branch(&principal, Feature::InspectionScheduleManage, branch)
        .map_err(RestError::from_kernel)?;
    state
        .store
        .change_schedule(ChangeInspectionSchedule {
            actor: principal.user_id,
            schedule_id,
            expected_updated_at: request.expected_updated_at,
            reason: request.reason,
            change,
        })
        .await
        .map(Json)
        .map_err(RestError::from_store)
}
