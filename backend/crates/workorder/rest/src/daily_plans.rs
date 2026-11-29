// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub(super) async fn list_daily_plans(
    State(state): State<WorkOrderRestState>,
    headers: HeaderMap,
    Query(query): Query<ListDailyPlansQuery>,
) -> Result<Json<DailyPlanListResponse>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let branch_scope = console_platform_authz::visible_feature_scope(
        &principal,
        &[
            Feature::DailyPlanRequest,
            Feature::DailyPlanReview,
            Feature::OrgWideQueueTriage,
        ],
    )
    .map_err(RestError::from_kernel)?;
    if query.limit.is_some_and(|n| n == 0 || n > 100) {
        return Err(RestError::bad_request("limit must be 1 through 100"));
    }
    let reviewer_scope = console_platform_authz::visible_feature_scope(
        &principal,
        &[Feature::DailyPlanReview, Feature::OrgWideQueueTriage],
    )
    .unwrap_or_else(|_| BranchScope::Branches(Default::default()));
    let plan_date = query
        .plan_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            time::Date::parse(
                value,
                time::macros::format_description!("[year]-[month]-[day]"),
            )
            .map_err(|_| RestError::bad_request("plan_date must use YYYY-MM-DD"))
        })
        .transpose()?;
    // Admins triage the queue org-wide so DRAFT/REQUESTED plans in any branch are
    // reachable (#19.17); other roles keep their explicit branch set.

    let page = state
        .store
        .list_daily_plans_window(
            DailyPlanListQuery {
                branch_scope,
                plan_date,
            },
            query.offset.unwrap_or_default(),
            query.limit,
            Some((principal.user_id, reviewer_scope)),
        )
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(DailyPlanListResponse { items: page.items }))
}

pub(super) async fn create_daily_plan(
    State(state): State<WorkOrderRestState>,
    headers: HeaderMap,
    Json(body): Json<CreateDailyPlanRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    authorize(
        &principal,
        Action::new(Feature::DailyPlanRequest),
        body.branch_id,
    )
    .map_err(RestError::from_kernel)?;
    if principal.user_id != body.mechanic_id {
        authorize(
            &principal,
            Action::new(Feature::DailyPlanReview),
            body.branch_id,
        )
        .map_err(RestError::from_kernel)?;
    }
    let items = body
        .items
        .into_iter()
        .map(|item| DailyPlanItemInput {
            work_order_id: item.work_order_id,
            description: item.description,
        })
        .collect();
    let summary = state
        .store
        .create_scoped_daily_plan(
            CreateDailyPlanCommand {
                actor: principal.user_id,
                branch_id: body.branch_id,
                mechanic_id: body.mechanic_id,
                plan_date: body.plan_date,
                items,
                trace: TraceContext::generate(),
                occurred_at: time::OffsetDateTime::now_utc(),
            },
            [Feature::WorkOrderReadAll, Feature::DailyPlanReview]
                .into_iter()
                .all(|f| authorize(&principal, Action::new(f), body.branch_id).is_err()),
        )
        .await
        .map_err(RestError::from_store)?;
    Ok((StatusCode::CREATED, Json(summary)))
}
