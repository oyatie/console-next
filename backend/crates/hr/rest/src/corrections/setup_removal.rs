// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET`/`POST /employees/setup-removals`: during setup, a department, workplace or legal entity
//! goes with the people still in it (their department cleared, or moved, or their registrations
//! cancelled), in one transaction.

use axum::extract::{Query, State};
use axum::{Extension, Json};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::setup_removal::{
    SetupRemovalPeople, SetupRemovalPlace, SetupRemovalReceipt, SetupRemovalRequest,
};
use console_platform_authz::Principal;

use crate::HrApiError;

pub(super) async fn setup_removal_people(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Query(at): Query<SetupRemovalPlace>,
) -> Result<Json<SetupRemovalPeople>, HrApiError> {
    Ok(Json(hr.setup_removal_people(&principal, at).await?))
}

pub(super) async fn setup_remove_place(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Json(body): Json<SetupRemovalRequest>,
) -> Result<Json<SetupRemovalReceipt>, HrApiError> {
    Ok(Json(hr.setup_remove_place(principal, body).await?))
}
