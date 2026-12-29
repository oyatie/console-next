//! BW-17 change-request routes. Lane PEOPLE-A. INTEG mounts [`router`] inside
//! the authenticated HR router (the `Principal` extension comes from there)
//! and registers [`CHANGE_REQUESTS_ROUTE_PATHS`].

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::requests::counts::ChangeRequestCountsResponse;
use console_hr_adapter_postgres::requests::values::RequestedChanges;
use console_hr_adapter_postgres::requests::{
    ChangeRequestListQuery, ChangeRequestPage, ChangeRequestResponse, CreateChangeRequest,
    DecideChangeRequest,
};
use console_platform_authz::Principal;
use uuid::Uuid;

use crate::HrApiError;

pub const CHANGE_REQUESTS_PATH: &str = "/api/v1/change-requests";
pub const CHANGE_REQUESTS_COUNTS_PATH: &str = "/api/v1/change-requests/counts";
pub const CHANGE_REQUEST_DECIDE_PATH: &str = "/api/v1/change-requests/{id}/decide";
pub const CHANGE_REQUEST_VALUES_PATH: &str = "/api/v1/change-requests/{id}/values";
pub const CHANGE_REQUESTS_ROUTE_PATHS: &[&str] = &[
    CHANGE_REQUESTS_PATH,
    CHANGE_REQUESTS_COUNTS_PATH,
    CHANGE_REQUEST_DECIDE_PATH,
    CHANGE_REQUEST_VALUES_PATH,
];

pub fn router(hr: HrService) -> Router {
    Router::new()
        .route(CHANGE_REQUESTS_PATH, get(list).post(create))
        .route(CHANGE_REQUESTS_COUNTS_PATH, get(counts))
        .route(CHANGE_REQUEST_DECIDE_PATH, post(decide))
        .route(CHANGE_REQUEST_VALUES_PATH, get(values))
        .with_state(hr)
}

async fn counts(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
) -> Result<Json<ChangeRequestCountsResponse>, HrApiError> {
    Ok(Json(hr.change_request_counts(principal).await?))
}

async fn list(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<ChangeRequestListQuery>,
) -> Result<Json<ChangeRequestPage>, HrApiError> {
    Ok(Json(hr.list_change_requests(principal, query).await?))
}

async fn create(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Json(body): Json<CreateChangeRequest>,
) -> Result<(StatusCode, Json<ChangeRequestResponse>), HrApiError> {
    let created = hr.create_change_request(principal, body).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn decide(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Json(body): Json<DecideChangeRequest>,
) -> Result<Json<ChangeRequestResponse>, HrApiError> {
    let holders = crate::corrections::holders::second_person_context(&hr, &principal, None).await?;
    Ok(Json(
        hr.decide_change_request(principal, id, body, holders)
            .await?,
    ))
}

async fn values(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
) -> Result<Json<RequestedChanges>, HrApiError> {
    Ok(Json(hr.change_request_values(principal, id).await?))
}
