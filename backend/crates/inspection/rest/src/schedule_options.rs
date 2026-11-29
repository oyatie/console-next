// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_inspection_application::{ScheduleOptionKind, ScheduleOptions};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OptionsQuery {
    kind: ScheduleOptionKind,
    branch_id: Option<BranchId>,
    #[serde(default)]
    q: String,
    #[serde(default)]
    offset: i64,
}

pub(super) async fn list(
    State(state): State<InspectionRestState>,
    headers: HeaderMap,
    Query(query): Query<OptionsQuery>,
) -> Result<Json<ScheduleOptions>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    console_platform_authz::permit_capability(&principal, Feature::InspectionScheduleManage)
        .map_err(RestError::from_kernel)?;
    let page = state
        .store
        .schedule_options(
            query.kind,
            principal.session_branches(),
            query.branch_id,
            query.q,
            query.offset,
        )
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(page))
}
