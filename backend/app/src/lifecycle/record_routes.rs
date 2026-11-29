// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{LifecycleState, get_lifecycle, set_lifecycle_hold, transition_lifecycle};
use axum::{
    Router,
    extract::Path,
    response::IntoResponse,
    routing::{get, post},
};

pub const LIFECYCLE_PATH_TEMPLATE: &str = "/api/v1/lifecycles/{objectType}/{objectId}";
pub const LIFECYCLE_TRANSITION_PATH_TEMPLATE: &str =
    "/api/v1/lifecycles/{objectType}/{objectId}/transition";
pub const LIFECYCLE_HOLD_PATH_TEMPLATE: &str = "/api/v1/lifecycles/{objectType}/{objectId}/hold";

pub(super) fn router(state: LifecycleState) -> Router {
    let verifier = state.jwt_verifier.clone();
    let pool = state.pool.clone();
    let records = Router::new()
        .route(LIFECYCLE_PATH_TEMPLATE, get(get_lifecycle))
        .route(
            LIFECYCLE_TRANSITION_PATH_TEMPLATE,
            post(transition_lifecycle),
        )
        .route(LIFECYCLE_HOLD_PATH_TEMPLATE, post(set_lifecycle_hold))
        .with_state(state);
    console_platform_request_context::with_request_context(records, verifier, pool)
        .layer(axum::middleware::from_fn(module_lifecycle_admission))
}

// Some object types belong to enrolled modules. Mark the decoded
// object type before the shared authentication and idempotency boundary.
async fn module_lifecycle_admission(
    Path((object_type, _)): Path<(String, String)>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use console_platform_request_context::tenant_module::TenantModule;
    let module = match object_type.as_str() {
        "benefit_catalog_item" if cfg!(feature = "benefit") => Some(TenantModule::Benefits),
        "support_ticket" if cfg!(feature = "support-desk") => Some(TenantModule::Support),
        "benefit_catalog_item" | "support_ticket" => {
            return axum::http::StatusCode::NOT_FOUND.into_response();
        }
        _ => None,
    };
    if let Some(module) = module {
        request.extensions_mut().insert(module);
    }
    next.run(request).await
}
