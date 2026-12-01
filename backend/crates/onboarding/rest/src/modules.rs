// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_platform_request_context::tenant_module::TenantModule;

/// Personal task routes linked into the running API binary. Each route still enforces its own permissions.
#[derive(Clone, Copy, Default)]
pub struct PersonalTaskRoutes {
    pub location: bool,
    pub dispatch: bool,
    pub workspace: bool,
}

pub(super) async fn get(
    State(s): State<OnboardingRestState>,
    h: HeaderMap,
) -> Result<Response, RestError> {
    let a = actor(&s, &h).await?;
    let mut modules = s.store.modules(&a).await?;
    // Dispatch offers are served under the tenant's work-orders module, which answers 403 module_disabled when off.
    let dispatch = s.personal_tasks.dispatch
        && TenantModule::WorkOrders
            .enabled(s.store.pool(), a.org)
            .await
            .map_err(|_| {
                RestError(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "unavailable",
                    "module policy unavailable".into(),
                    vec![],
                    None,
                    None,
                )
            })?;
    for module in &mut modules {
        if module.key == "payroll" {
            module.ready &= s.payroll_compiled;
        }
    }
    for (key, ready) in [
        ("approvals", s.approvals_released),
        (
            "approval_submission",
            s.approvals_released && s.personal_tasks.workspace,
        ),
        ("personal_location", s.personal_tasks.location),
        ("dispatch_offers", dispatch),
    ] {
        modules.push(console_onboarding_domain::Module {
            key,
            ready,
            unblock: None,
        });
    }
    Ok(Json(modules).into_response())
}
