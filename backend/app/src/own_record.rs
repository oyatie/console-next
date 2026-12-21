// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sole operator on no roster creates their own person record and links their account to
//! it in one command: HR registers the person (unplaced, hired today) and identity binds the
//! account, in one transaction behind one passkey. The passkey binds the name before the
//! record exists, so a cancelled ceremony writes nothing, and a refusal leaves no record.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::directory::create::create_in_tx;
use console_hr_adapter_postgres::directory::normalize::normalize_create_employee_request;
use console_hr_adapter_postgres::directory::types::CreateEmployeeRequest;
use console_hr_rest::HrApiError;
use console_identity_adapter_postgres::{
    PgOrgError, PgOrgStore, self_binding::bind_in_tx, self_binding_own,
};
use console_platform_auth::{
    JwtVerifier, MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope, PasskeyService,
};
use console_platform_authz::Principal;
use console_platform_db::with_phase_audits;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub const OWN_RECORD_PATH: &str = "/api/v1/users/me/own-record";
pub const OWN_RECORD_PREPARE_PATH: &str = "/api/v1/users/me/own-record/prepare";
pub const ROUTE_PATHS: &[&str] = &[OWN_RECORD_PATH, OWN_RECORD_PREPARE_PATH];

#[derive(Clone)]
struct OwnRecordState {
    pool: PgPool,
    passkeys: Option<PasskeyService>,
}

pub(crate) fn router(
    pool: PgPool,
    verifier: Option<JwtVerifier>,
    passkeys: Option<PasskeyService>,
) -> Router {
    let router = Router::new()
        .route(OWN_RECORD_PATH, get(offer).post(create))
        .route(OWN_RECORD_PREPARE_PATH, post(prepare))
        .with_state(OwnRecordState {
            pool: pool.clone(),
            passkeys,
        });
    console_platform_request_context::with_request_context(router, verifier, pool)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrepareRequest {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRequest {
    name: String,
    step_up: Option<MobilePasskeyStepUpEnvelope>,
}

fn identity(error: PgOrgError) -> HrError {
    match error {
        PgOrgError::Domain(kernel) => HrError::from_kernel(kernel),
        PgOrgError::Db(db) => HrError::from(db),
    }
}

/// Answers whether the caller may create their own record; a refusal says why.
async fn offer(
    State(state): State<OwnRecordState>,
    Extension(principal): Extension<Principal>,
) -> Result<Json<Value>, HrApiError> {
    PgOrgStore::new(state.pool)
        .own_record_offer(principal.user_id)
        .await
        .map_err(identity)?;
    Ok(Json(json!({"offered": true})))
}

async fn prepare(
    State(state): State<OwnRecordState>,
    Extension(principal): Extension<Principal>,
    Json(body): Json<PrepareRequest>,
) -> Result<Json<MobilePasskeyStepUpBinding>, HrApiError> {
    let binding = PgOrgStore::new(state.pool)
        .prepare_own_record(principal.user_id, body.name.trim().to_owned())
        .await
        .map_err(identity)?;
    Ok(Json(binding))
}

// console-gate: state-changing-handler
async fn create(
    State(state): State<OwnRecordState>,
    Extension(principal): Extension<Principal>,
    Json(body): Json<CreateRequest>,
) -> Result<(StatusCode, Json<Value>), HrApiError> {
    let step_up = body.step_up.ok_or(HrError {
        status: StatusCode::PRECONDITION_REQUIRED,
        code: "step_up_required",
        message: "Confirm creating your record with your own passkey".to_owned(),
        errors: None,
        refusals: None,
    })?;
    let passkeys = state.passkeys.ok_or_else(|| {
        HrError::unavailable("Passkey step-up is not configured for this command")
    })?;
    let trace = console_platform_request_context::current_audit_context()
        .ok_or_else(|| HrError::internal("Request audit context is unavailable"))?
        .trace;
    let name = body.name.trim().to_owned();
    let (org, actor) = (principal.org_id, principal.user_id);
    let request = normalize_create_employee_request(CreateEmployeeRequest {
        name: name.clone(),
        hire_date: Some(today_kst().to_string()),
        idempotency_key: format!("own-record-{actor}"),
        ..Default::default()
    })?;
    let receipt = with_phase_audits::<_, _, HrError>(&state.pool, org, move |tx| {
        Box::pin(async move {
            let assertion =
                self_binding_own::admit_in_tx(tx, org, actor, &name, step_up, &passkeys)
                    .await
                    .map_err(identity)?;
            let ((detail, _, _), mut audits) =
                create_in_tx(tx, &principal, &request, Uuid::new_v4()).await?;
            let employee = detail.employee_id();
            let (attestation, bound) =
                bind_in_tx(tx, org, actor, employee, Some(&name), assertion, trace)
                    .await
                    .map_err(identity)?;
            audits.extend(bound);
            Ok((
                json!({"employee_id": employee, "attestation_id": attestation}),
                audits,
            ))
        })
    })
    .await?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
