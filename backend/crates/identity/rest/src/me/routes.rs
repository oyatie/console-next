use crate::context::resolve_request_principal;
use crate::error::RestError;
use crate::me::authz::served_authz_projection;
use crate::me::served_modules::ServedModules;
use crate::state::IdentityRestState;
use crate::users::dto::UpdateSelfRequest;
use axum::Json;
use axum::extract::{Extension, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use console_identity_application::{CurrentUser, UpdateSelfProfileCommand};
use console_kernel_core::TraceContext;
use console_platform_authz::Principal;
use time::OffsetDateTime;

// ---------------------------------------------------------------------------
// Self-profile handlers (any authenticated user)
// ---------------------------------------------------------------------------

pub(crate) async fn get_me(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    // A user can always read their own record regardless of branch scope.
    let summary = state
        .store
        .get_me_summary(principal.user_id)
        .await
        .map_err(RestError::from_store)?;
    let tenant = state
        .tenant_facts
        .read_tenant(principal.org_id)
        .await
        .map_err(RestError::from_kernel)?;
    Ok(Json(CurrentUser {
        user: summary,
        tenant: Some(tenant),
    }))
}

pub(crate) async fn update_me(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Json(body): Json<UpdateSelfRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    let summary = state
        .store
        .update_self_profile(UpdateSelfProfileCommand {
            user_id: principal.user_id,
            display_name: body.display_name,
            phone: body.phone,
            trace: TraceContext::generate(),
            occurred_at: OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(summary))
}

pub(crate) async fn get_me_authz(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    use console_platform_request_context::tenant_module::TenantModule;
    let tasks = (state.evaluation_tasks)(&principal);
    let (read_cycles, create_cycles) = (state.evaluation_cycles)(&principal);
    let (read_benefits, manage_benefits) = (state.benefit_access)(&principal);
    let (read_compliance, manage_compliance) = (state.compliance_access)(&principal);
    let (read_consulting, manage_consulting) = (state.consulting_access)(&principal);
    let (read_integrity, triage_integrity) = (state.integrity_access)(&principal);
    use console_platform_authz::Feature;
    let may = |feature| console_platform_authz::permit_capability(&principal, feature).is_ok();
    let (registry, rentals) = state.equipment_served;
    let sales = state.sales_served && may(Feature::SalesManage);
    let kpi = state.reporting_served && may(Feature::KpiRead);
    let diary = state.reporting_served && may(Feature::DailyPlanReview);
    let schedules = state.inspections_served && may(Feature::InspectionScheduleManage);
    let rounds = state.inspections_served && may(Feature::InspectionRoundComplete);
    let requested = [
        (TenantModule::WorkOrders, state.work_orders_served),
        (TenantModule::Equipment, registry || rentals),
        (TenantModule::Reporting, kpi || diary),
        (TenantModule::Sales, sales),
        (
            TenantModule::Polls,
            state.polls_served && (state.calendar_access)(&principal),
        ),
        (TenantModule::Support, state.support_desk_served),
        (TenantModule::Notices, state.notices_served),
        (TenantModule::Inspections, schedules || rounds),
        (
            TenantModule::Consulting,
            read_consulting || manage_consulting,
        ),
        (
            TenantModule::Compliance,
            read_compliance || manage_compliance,
        ),
        (
            TenantModule::Evaluation,
            tasks || read_cycles || create_cycles,
        ),
        (TenantModule::Benefits, read_benefits || manage_benefits),
        (TenantModule::Calendar, (state.calendar_access)(&principal)),
        (TenantModule::Integrity, read_integrity || triage_integrity),
        (
            TenantModule::Notifications,
            state.notification_center_served,
        ),
    ]
    .into_iter()
    .filter_map(|(module, allowed)| allowed.then_some(module))
    .collect();
    let enabled = TenantModule::enabled_modules(state.pool(), principal.org_id, requested)
        .await
        .map_err(RestError::from_kernel)?;
    let evaluation = enabled.contains(&TenantModule::Evaluation);
    let support = enabled.contains(&TenantModule::Support);
    let staff = support && (state.support_staff)(&principal);
    let notices = enabled.contains(&TenantModule::Notices);
    let reporting = enabled.contains(&TenantModule::Reporting);
    let inspections = enabled.contains(&TenantModule::Inspections);
    let benefits = enabled.contains(&TenantModule::Benefits);
    let compliance = enabled.contains(&TenantModule::Compliance);
    let consulting = enabled.contains(&TenantModule::Consulting);
    let calendar = enabled.contains(&TenantModule::Calendar);
    let integrity = enabled.contains(&TenantModule::Integrity);
    // The review list is open to every caller its door admits; the entry waits for an enrollment.
    let tasks = evaluation
        && tasks
        && (state.evaluation_enrolled)(state.pool().clone(), principal.org_id, principal.user_id)
            .await
            .map_err(RestError::from_kernel)?;
    Ok(Json(served_authz_projection(
        &principal,
        ServedModules {
            work_orders: enabled.contains(&TenantModule::WorkOrders),
            equipment: (
                enabled.contains(&TenantModule::Equipment) && registry,
                enabled.contains(&TenantModule::Equipment) && rentals,
            ),
            mail: state.mail_served,
            notification_center: enabled.contains(&TenantModule::Notifications),
            documents: state.documents_served,
            sales: enabled.contains(&TenantModule::Sales),
            analytics_projection: (state.projection_available)(&principal),
            integrity: (integrity && read_integrity, integrity && triage_integrity),
            ledger: (state.ledger_access)(&principal),
            evidence: if compliance {
                (state.evidence_access)(&principal)
            } else {
                (false, false, false)
            },
            compliance: (
                compliance && read_compliance,
                compliance && manage_compliance,
            ),
            polls: enabled.contains(&TenantModule::Polls),
            support: (support, staff, staff && may(Feature::WorkOrderStart)),
            notices: (
                notices,
                notices && console_platform_authz::authorize_publication(&principal, None).is_ok(),
            ),
            reporting: (reporting && kpi, reporting && diary),
            inspections: (inspections && schedules, inspections && rounds),
            benefits: (benefits && read_benefits, benefits && manage_benefits),
            consulting: (
                consulting && read_consulting,
                consulting && manage_consulting,
            ),
            calendar,
            evaluation_tasks: tasks,
            evaluation_cycles: (evaluation && read_cycles, evaluation && create_cycles),
        },
    )))
}
