// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET`/`POST /employees/setup-removals`: during setup, a department, workplace or legal entity
//! goes with the people still in it (their department cleared, or moved, or their registrations
//! cancelled), in one transaction. `GET`/`POST /employees/setup-start-over`: the whole setup goes,
//! as one job.

use axum::extract::{Query, State};
use axum::{Extension, Json};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::setup_removal::{
    SetupRemovalPeople, SetupRemovalPlace, SetupRemovalReceipt, SetupRemovalRequest,
};
use console_hr_adapter_postgres::setup_reset::{SetupResetJob, SetupResetRequest, SetupResetView};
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

/// `GET /employees/setup-start-over`: what starting over would remove now, and the latest job.
pub(super) async fn setup_reset_view(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
) -> Result<Json<SetupResetView>, HrApiError> {
    Ok(Json(hr.setup_reset_view(&principal).await?))
}

/// `POST /employees/setup-start-over`: queues the start over of the counts the dialog showed; 202
/// with the job to follow.
pub(super) async fn start_setup_reset(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Json(shown): Json<SetupResetRequest>,
) -> Result<(axum::http::StatusCode, Json<SetupResetJob>), HrApiError> {
    let job = hr.start_setup_reset(principal, shown.into()).await?;
    Ok((axum::http::StatusCode::ACCEPTED, Json(job)))
}
