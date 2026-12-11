//! Bulk personnel order preview and batch history routes (same bulk gate in service).

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::lifecycle::bulk_history::{
    BulkLifecycleBatchPage, BulkLifecycleHistoryQuery,
};
use console_hr_adapter_postgres::lifecycle::bulk_preview::BulkLifecyclePreview;
use console_hr_adapter_postgres::lifecycle::requests::BulkEmployeeLifecycleEventRequest;
use console_platform_authz::Principal;

use crate::HrApiError;

pub const BULK_LIFECYCLE_PATH: &str = "/api/v1/employees/lifecycle-events/bulk";
pub const BULK_LIFECYCLE_PREVIEW_PATH: &str = "/api/v1/employees/lifecycle-events/bulk/preview";
pub const BULK_LIFECYCLE_ROUTE_PATHS: &[&str] = &[BULK_LIFECYCLE_PREVIEW_PATH];

pub fn router(service: HrService) -> Router {
    Router::new()
        .route(BULK_LIFECYCLE_PATH, get(list_batches))
        .route(BULK_LIFECYCLE_PREVIEW_PATH, post(preview))
        .with_state(service)
}

async fn list_batches(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<BulkLifecycleHistoryQuery>,
) -> Result<Json<BulkLifecycleBatchPage>, HrApiError> {
    Ok(Json(
        service
            .list_bulk_lifecycle_batches(principal, query)
            .await?,
    ))
}

async fn preview(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Json(body): Json<BulkEmployeeLifecycleEventRequest>,
) -> Result<Json<BulkLifecyclePreview>, HrApiError> {
    Ok(Json(
        service
            .preview_bulk_lifecycle_events(principal, body)
            .await?,
    ))
}
