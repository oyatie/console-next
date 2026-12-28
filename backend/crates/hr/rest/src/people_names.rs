// SPDX-License-Identifier: LicenseRef-Proprietary
//! The name, number and place of the people an exit, an appointment or an account line is about, for a holder who may
//! not read their record.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    routing::get,
};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::directory::read_names::{PeopleNamesPage, PeopleNamesQuery};
use console_platform_authz::Principal;

use crate::HrApiError;

pub const PEOPLE_NAMES_PATH: &str = "/api/v1/employees/names";
pub const NAMES_ROUTE_PATHS: &[&str] = &[PEOPLE_NAMES_PATH];

pub fn router(service: HrService) -> Router {
    Router::new()
        .route(PEOPLE_NAMES_PATH, get(names))
        .with_state(service)
}

async fn names(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<PeopleNamesQuery>,
) -> Result<Json<PeopleNamesPage>, HrApiError> {
    Ok(Json(hr.people_names(principal, query).await?))
}
