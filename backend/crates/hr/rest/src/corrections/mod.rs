//! BW-18 correction routes. Lane PEOPLE-A. INTEG mounts [`router`] inside the
//! authenticated HR router (the `Principal` extension comes from there) and
//! registers [`CORRECTIONS_ROUTE_PATHS`]. The `PasskeyService` verifies the
//! IDENTITY_MERGE step-up and a sole holder's correction step-up inside the
//! write transaction.

pub(crate) mod holders;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use axum::{Extension, Json, Router};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::corrections::identity::{
    IdentityResolutionOutcome, ResolveIdentityRequest,
};
use console_hr_adapter_postgres::corrections::read::{
    EmployeeCorrectionPage, EmployeeCorrectionsQuery,
};
use console_hr_adapter_postgres::corrections::{CorrectEmployeeRequest, CorrectionOutcome};
use console_hr_adapter_postgres::pay_right::is_pay_field;
use console_hr_adapter_postgres::registration_void::ends::EmployeeEndOptions;
use console_hr_adapter_postgres::registration_void::list::VoidedEmployee;
use console_hr_adapter_postgres::registration_void::{
    BulkSetupDeleteRequest, BulkSetupDeleteResponse, SetupDeleteRequest, VoidEmployeeRequest,
    VoidOutcome,
};
use console_hr_adapter_postgres::requests::approval_class;
use console_hr_domain::requests::ChangeRequestKind;
use console_platform_auth::PasskeyService;
use console_platform_authz::{Feature, Principal};
use uuid::Uuid;

use crate::HrApiError;

mod setup_removal;
use setup_removal::{
    setup_removal_people, setup_remove_place, setup_reset_view, start_setup_reset,
};

pub const EMPLOYEE_CORRECTION_PATH: &str = "/api/v1/employees/{id}";
pub const EMPLOYEE_CORRECTIONS_PATH: &str = "/api/v1/employees/{id}/corrections";
pub const IDENTITY_RESOLUTION_PATH: &str = "/api/v1/employees/{id}/identity-resolution";
/// MR-26: registration void after go-live (`DELETE` on
/// [`EMPLOYEE_CORRECTION_PATH`] is the SETUP delete).
pub const EMPLOYEE_VOID_PATH: &str = "/api/v1/employees/{id}/void";
/// MR-26: the "voided registrations" list.
pub const EMPLOYEE_VOIDS_PATH: &str = "/api/v1/employees/voided";
// --- lane: CRUD ---
/// Registration void or exit: which way the record ends, and why not the other.
pub const EMPLOYEE_END_OPTIONS_PATH: &str = "/api/v1/employees/{id}/end-options";
/// The setup removal of a place with its people: who it touches (GET), and the removal (POST).
pub const SETUP_REMOVALS_PATH: &str = "/api/v1/employees/setup-removals";
/// The setup delete of many people at once (POST).
pub const SETUP_DELETES_PATH: &str = "/api/v1/employees/setup-deletes";
/// Start over during setup: what it removes and the latest job (GET), and the job (POST).
pub const SETUP_START_OVER_PATH: &str = "/api/v1/employees/setup-start-over";
pub const CORRECTIONS_ROUTE_PATHS: &[&str] = &[
    SETUP_REMOVALS_PATH,
    SETUP_DELETES_PATH,
    SETUP_START_OVER_PATH,
    EMPLOYEE_CORRECTION_PATH,
    EMPLOYEE_CORRECTIONS_PATH,
    IDENTITY_RESOLUTION_PATH,
    EMPLOYEE_VOID_PATH,
    EMPLOYEE_VOIDS_PATH,
    EMPLOYEE_END_OPTIONS_PATH,
];

#[derive(Clone)]
struct CorrectionsState {
    hr: HrService,
    passkeys: PasskeyService,
}

/// The routes that may need a step-up. `PATCH` only on `/employees/{id}`:
/// INTEG merges it with the directory's `GET` (and [`setup_router`]'s
/// `DELETE`) on the same path.
pub fn router(hr: HrService, passkeys: PasskeyService) -> Router {
    Router::new()
        .route(EMPLOYEE_CORRECTION_PATH, patch(correct))
        .route(IDENTITY_RESOLUTION_PATH, post(resolve_identity))
        .route(EMPLOYEE_VOID_PATH, post(void))
        .with_state(CorrectionsState { hr, passkeys })
}

/// MR-26 routes that never take a step-up (the SETUP delete, the voided
/// list), so they are mounted even without WebAuthn: the first-run SETUP
/// undo must exist in every deployment.
pub fn setup_router(hr: HrService) -> Router {
    Router::new()
        .route(EMPLOYEE_CORRECTION_PATH, delete(setup_delete))
        .route(EMPLOYEE_CORRECTIONS_PATH, get(list_corrections))
        .route(EMPLOYEE_VOIDS_PATH, get(list_voided))
        .route(EMPLOYEE_END_OPTIONS_PATH, get(end_options))
        .route(
            SETUP_REMOVALS_PATH,
            get(setup_removal_people).post(setup_remove_place),
        )
        .route(SETUP_DELETES_PATH, post(bulk_setup_delete))
        .route(
            SETUP_START_OVER_PATH,
            get(setup_reset_view)
                .post(start_setup_reset)
                .layer(axum::middleware::map_request(
                    setup_removal::reset_content_type,
                )),
        )
        .with_state(hr)
}

/// 200 when everything applied; 202 when a field waits for a second person.
fn status(pending: bool) -> StatusCode {
    if pending {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    }
}

async fn correct(
    State(state): State<CorrectionsState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Json(body): Json<CorrectEmployeeRequest>,
) -> Result<(StatusCode, Json<CorrectionOutcome>), HrApiError> {
    // Another pay is approved by somebody who may change it too.
    let features: &[Feature] = if body.changes.keys().any(|field| is_pay_field(field)) {
        &[Feature::EmployeeDirectoryManage, Feature::PayrollRunManage]
    } else {
        &[Feature::EmployeeDirectoryManage]
    };
    let holders = holders::second_person_holding(
        &state.hr,
        &principal,
        approval_class(ChangeRequestKind::ProfileCorrection)?,
        features,
    )
    .await?;
    let outcome = state
        .hr
        .correct_employee(principal, &state.passkeys, id, body, holders)
        .await?;
    Ok((status(outcome.pending_request.is_some()), Json(outcome)))
}

async fn resolve_identity(
    State(state): State<CorrectionsState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Json(body): Json<ResolveIdentityRequest>,
) -> Result<(StatusCode, Json<IdentityResolutionOutcome>), HrApiError> {
    let holders = holders::second_person_context(
        &state.hr,
        &principal,
        approval_class(ChangeRequestKind::IdentityReview)?,
    )
    .await?;
    let outcome = state
        .hr
        .resolve_identity(principal, &state.passkeys, id, body, holders)
        .await?;
    Ok((status(outcome.pending_request.is_some()), Json(outcome)))
}

async fn end_options(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
) -> Result<Json<EmployeeEndOptions>, HrApiError> {
    Ok(Json(hr.employee_end_options(&principal, id).await?))
}

async fn setup_delete(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Json(body): Json<SetupDeleteRequest>,
) -> Result<Json<VoidOutcome>, HrApiError> {
    Ok(Json(hr.setup_delete_employee(principal, id, body).await?))
}

/// With `Prefer: respond-async` the people are cancelled as a job (202 and the job); without it, one synchronous
/// request of up to 550 ids, as released clients send it.
async fn bulk_setup_delete(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    headers: axum::http::HeaderMap,
    Json(body): Json<BulkSetupDeleteRequest>,
) -> Result<axum::response::Response, HrApiError> {
    use axum::response::IntoResponse;
    if crate::lifecycle_bulk_job::prefers_async(&headers) {
        let key = crate::lifecycle_bulk_job::idempotency_key(&headers)?;
        let (job, _) = hr
            .submit_setup_delete_job(principal.clone(), key, body)
            .await?;
        return Ok(crate::lifecycle_bulk_job::accepted(&hr, &principal, job));
    }
    let done: BulkSetupDeleteResponse = hr.bulk_setup_delete_employees(principal, body).await?;
    Ok(Json(done).into_response())
}

async fn void(
    State(state): State<CorrectionsState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Json(body): Json<VoidEmployeeRequest>,
) -> Result<(StatusCode, Json<VoidOutcome>), HrApiError> {
    let holders = holders::second_person_context(
        &state.hr,
        &principal,
        approval_class(ChangeRequestKind::EmployeeVoid)?,
    )
    .await?;
    let outcome = state
        .hr
        .void_employee(principal, &state.passkeys, id, body, holders)
        .await?;
    Ok((status(outcome.pending_request.is_some()), Json(outcome)))
}

async fn list_voided(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
) -> Result<Json<Vec<VoidedEmployee>>, HrApiError> {
    Ok(Json(hr.list_voided(principal).await?))
}

async fn list_corrections(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Query(query): Query<EmployeeCorrectionsQuery>,
) -> Result<Json<EmployeeCorrectionPage>, HrApiError> {
    Ok(Json(hr.employee_corrections(principal, id, query).await?))
}
