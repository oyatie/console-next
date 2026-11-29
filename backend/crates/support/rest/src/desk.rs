// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub const CUSTOMER_INTAKE: &str = "/api/v1/support/customer-intake";
pub const OPTIONS: &str = "/api/v1/support/options";
pub const ROUTES: &[&str] = &[
    SUPPORT_TICKETS_PATH,
    SUPPORT_TICKET_PATH_TEMPLATE,
    SUPPORT_TICKET_ASSIGN_PATH_TEMPLATE,
    SUPPORT_TICKET_TRANSITION_PATH_TEMPLATE,
    SUPPORT_TICKET_COMMENTS_PATH_TEMPLATE,
    SUPPORT_TICKET_LINK_PATH_TEMPLATE,
    SUPPORT_TICKET_ACCEPTANCE_PATH_TEMPLATE,
    revisions::CLASSIFICATION,
    revisions::CORRECTION,
    revisions::HISTORY,
    CUSTOMER_INTAKE,
    OPTIONS,
];

/// Narrow list reads to the branches where a concrete management decision succeeds.
pub fn staff_scope(principal: &Principal) -> Result<BranchScope, KernelError> {
    let action = Action::new(Feature::AssigneeManage);
    if authorize_capability(principal, action).is_ok() {
        return Ok(principal.branch_scope.clone());
    }
    let mut allowed = std::collections::BTreeSet::new();
    for grant in &principal.effective_feature_grants {
        if grant.feature == Feature::AssigneeManage
            && let BranchScope::Branches(branches) = &grant.branch_scope
        {
            allowed.extend(
                branches
                    .iter()
                    .filter(|b| authorize(principal, action, **b).is_ok())
                    .copied(),
            );
        }
    }
    if allowed.is_empty() {
        return Err(KernelError::forbidden("support desk authority is required"));
    }
    Ok(BranchScope::Branches(allowed))
}

#[derive(Deserialize)]
struct Options {
    kind: console_support_adapter_postgres::options::OptionKind,
    branch_id: Option<BranchId>,
    site_id: Option<SiteId>,
    q: Option<String>,
    offset: Option<i64>,
}

async fn options(
    State(state): State<SupportRestState>,
    headers: HeaderMap,
    Query(params): Query<Options>,
) -> Result<impl IntoResponse, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let scope = staff_scope(&principal).map_err(RestError::from_kernel)?;
    state
        .store
        .desk_options(
            scope,
            params.kind,
            params.branch_id,
            params.site_id,
            params.q.unwrap_or_default(),
            params.offset.unwrap_or(0),
        )
        .await
        .map(Json)
        .map_err(RestError::from_store)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TenantSupportIntakeRequest {
    category: TicketCategory,
    priority: TicketPriority,
    title: String,
    body: String,
    requester_name: String,
    requester_contact: String,
}

async fn intake(
    State(state): State<SupportRestState>,
    headers: HeaderMap,
    Json(body): Json<TenantSupportIntakeRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    state
        .store
        .customer_intake_for(
            CreateCustomerIntakeCommand {
                category: body.category,
                priority: body.priority,
                title: body.title,
                body: body.body,
                requester_name: body.requester_name,
                requester_contact: body.requester_contact,
                trace: TraceContext::generate(),
                occurred_at: OffsetDateTime::now_utc(),
            },
            Some(principal.user_id),
        )
        .await
        .map_err(RestError::from_store)?;
    Ok((StatusCode::ACCEPTED, Json(IntakeAck { status: "received" })))
}

pub(super) fn routes() -> Router<SupportRestState> {
    revisions::routes()
        .route(CUSTOMER_INTAKE, post(intake))
        .route(OPTIONS, get(options))
}
