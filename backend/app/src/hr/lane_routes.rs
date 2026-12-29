//! The hr-rest routers the B3 lanes ship for INTEG to mount (EMP-MODEL,
//! LIFE, PEOPLE-A), the B4 IMPORT half (EMP-CREATE minimum-wage hint, BW-19
//! rehire) and BW-38 change sets (the EMP-RECORD HR record card router is mounted in
//! routes/people.rs) and the IMPORT-2 identity routes (resident registration number,
//! employee number change,
//! renumbering). They are merged inside the authenticated HR router, so the `Principal` extension
//! comes from the same request-context layer; their paths are registered as
//! their own `CONFIGURED_ROUTE_SURFACES` entries.

use axum::{Router, routing::post};
use console_hr_adapter_postgres::HrService;
use console_hr_rest::{
    bulk_corrections, bulk_lifecycle, change_sets, checklist, contract, corrections, data_health,
    exit_cases, fixed_term, identity, intake, job_title, lifecycle_bulk_job, lifecycle_void,
    me_profile, notices, profile, reconcile, register_facts, registration, requests, unit_position,
};
use console_platform_auth::{JwtVerifier, PasskeyService};
use sqlx::PgPool;

use super::{
    EMPLOYEES_IMPORT_PATH, EMPLOYEES_IMPORT_PREVIEW_PATH, HR_ATTENDANCE_IMPORT_PREVIEW_PATH,
    HrState, import_employees, preview_attendance_import, preview_employee_import,
};

// --- lane: PEOPLE-B --- the hr-rest directory handlers take the HrService.
impl axum::extract::FromRef<HrState> for Option<PasskeyService> {
    fn from_ref(state: &HrState) -> Self {
        state.passkey_step_up.clone()
    }
}

impl axum::extract::FromRef<HrState> for HrService {
    fn from_ref(state: &HrState) -> Self {
        state.hr.clone()
    }
}

impl HrState {
    /// The step-up verifier for the BW-18 corrections (see [`merge`]).
    #[must_use]
    pub fn with_passkey_step_up(mut self, passkeys: Option<PasskeyService>) -> Self {
        self.passkey_step_up = passkeys;
        self
    }
}

/// `corrections` verifies its step-ups with the policy passkey service; with
/// no WebAuthn configured (auth off) the correction routes are not mounted, so
/// a correction can never skip its step-up. Its step-up-free MR-26 routes
/// (SETUP delete, voided list) are always mounted.
pub(super) fn merge(router: Router, state: &HrState) -> Router {
    let hr: &HrService = &state.hr;
    let router = router
        .merge(identity::router(
            hr.clone(),
            state.rrn_vault.clone(),
            state.passkey_step_up.clone(),
        ))
        .merge(data_health::router(hr.clone()))
        .merge(profile::router(hr.clone()))
        .merge(contract::router(hr.clone()))
        .merge(checklist::router(hr.clone()))
        .merge(fixed_term::router(hr.clone()))
        .merge(console_hr_rest::exit_guards::router(hr.clone()))
        .merge(job_title::router(hr.clone()))
        .merge(console_hr_rest::people_names::router(hr.clone()))
        .merge(console_hr_rest::roster_field::router(hr.clone()))
        .merge(lifecycle_void::router(
            hr.clone(),
            state.passkey_step_up.clone(),
        ))
        .merge(lifecycle_bulk_job::router(hr.clone()))
        .merge(requests::router(hr.clone()))
        .merge(registration::router(hr.clone()))
        .merge(intake::router(hr.clone()))
        .merge(console_hr_rest::import_form::router(hr.clone()))
        .merge(console_hr_rest::import_runs::router(
            hr.clone(),
            state.passkey_step_up.clone(),
        ))
        .merge(change_sets::router(hr.clone()))
        .merge(register_facts::router(hr.clone()))
        .merge(corrections::setup_router(hr.clone()))
        // BE-EMP-UI: bulk appointment preview, appointment notice,
        // migration reconciliation.
        .merge(bulk_lifecycle::router(hr.clone()))
        .merge(notices::router(hr.clone()))
        .merge(reconcile::router(hr.clone()))
        .merge(exit_cases::router(hr.clone()))
        .merge(unit_position::router(hr.clone()))
        .merge(me_profile::router(
            hr.clone(),
            state.passkey_step_up.clone(),
        ));
    match state.passkey_step_up.clone() {
        Some(passkeys) => router
            .merge(corrections::router(hr.clone(), passkeys.clone()))
            .merge(bulk_corrections::router(hr.clone(), passkeys)),
        None => router,
    }
}

pub(super) fn merge_import_uploads(
    router: Router,
    state: &HrState,
    verifier: Option<JwtVerifier>,
    pool: PgPool,
    max_body_bytes: usize,
) -> Router {
    let imports = Router::new()
        .route(
            HR_ATTENDANCE_IMPORT_PREVIEW_PATH,
            post(preview_attendance_import),
        )
        .route(EMPLOYEES_IMPORT_PATH, post(import_employees))
        .route(EMPLOYEES_IMPORT_PREVIEW_PATH, post(preview_employee_import))
        .with_state(state.clone());
    router.merge(
        console_platform_request_context::with_request_context_body_limit(
            imports,
            verifier,
            pool,
            max_body_bytes,
        ),
    )
}
