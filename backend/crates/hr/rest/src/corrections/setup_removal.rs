// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET`/`POST /employees/setup-removals`: during setup, a department, workplace or legal entity
//! goes with the people still in it (their department cleared, or moved, or their registrations
//! cancelled), in one transaction. `GET`/`POST /employees/setup-start-over`: the whole setup goes,
//! as one job.

use axum::body::HttpBody;
use axum::extract::{Query, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::{Extension, Json};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::setup_removal::{
    SetupRemovalPeople, SetupRemovalPlace, SetupRemovalReceipt, SetupRemovalRequest,
};
use console_hr_adapter_postgres::setup_reset::{SetupResetJob, SetupResetRequest, SetupResetView};
use console_kernel_core::KernelError;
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

/// Axum's optional JSON extractor treats any untyped body as missing. Only use
/// the legacy contract for a known empty POST, regardless of the client's headers.
pub(super) async fn reset_content_type(mut request: Request) -> Result<Request, HrApiError> {
    if request.method() == axum::http::Method::POST {
        if request.body().is_end_stream() || request.body().size_hint().exact() == Some(0) {
            request.headers_mut().remove(CONTENT_TYPE);
        } else if !request.headers().contains_key(CONTENT_TYPE) {
            return Err(KernelError::validation("send setup counts as application/json").into());
        }
    }
    Ok(request)
}

pub(super) async fn start_setup_reset(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    body: Option<Json<SetupResetRequest>>,
) -> Result<(axum::http::StatusCode, Json<SetupResetJob>), HrApiError> {
    let shown = match body {
        Some(Json(counts)) => counts.into(),
        // Older clients had no count precondition. Take a snapshot before waiting for
        // the write lock so changes during the wait still cancel the submission.
        None => hr.setup_reset_view(&principal).await?.counts,
    };
    let job = hr.start_setup_reset(principal, shown).await?;
    Ok((axum::http::StatusCode::ACCEPTED, Json(job)))
}
