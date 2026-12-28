//! Read-only REST API for the payroll draft-run staging tables
//! (`payroll_draft_runs`/`payroll_draft_lines`, migration 0074).
//!
//! # What this is — and is NOT
//!
//! `payroll_draft_runs`/`payroll_draft_lines` are *pre-calculation readiness*
//! rows: work-day/hour counts and `*_source_present` booleans, gated
//! `BLOCKED_LEGAL_GATE` by default. They store **no won amount** — the real
//! per-employee deduction math (`console_payroll_domain::build_employee_payroll_draft`)
//! is a pure in-memory function with no persistence anywhere in this schema.
//! `/payslips/me` (`/me/lines` below) is therefore a self-service view of
//! draft READINESS data, not an issued payslip: it must not return vault
//! document fields (`kind`, `legal_basis`, `confirmed_at`, inbox doc id) or
//! won amounts. Issued payslips live in the statutory-notice vault
//! (`GET /api/v1/me/inbox-docs?filter=kind:payslip`, `console-inbox-rest`).
//!
//! # Access
//!
//! Run reads and commands use Cedar pay:view or pay:edit at the tenant
//! node, with live facts from the canonical loader. Runs do not yet carry a
//! legal entity, so narrower grants cannot read tenant-wide rows or totals.
//! Own readiness uses Cedar employee_self_read on the caller's linked record.
//!
//! # Audit
//!
//! `/runs` and `/runs/{id}` read another person's compensation-adjacent data,
//! so each read is itself an audited event (`with_audits`), mirroring the
//! `office.rs::issue_session_version` / `lib.rs::audit_read_event` pattern.
//! `/me/lines` is a self-scoped read of the caller's own data — never
//! audited, mirroring `GET /api/v1/hr/attendance-records/me`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod openapi;
pub use openapi::OPENAPI_FRAGMENT;

mod access;
mod closed_attendance;
mod error;
pub(crate) use error::{RestError, rest_error_from_request_context};
mod exports;
mod exports_bank;
mod exports_format;
mod lifecycle;
mod lifecycle_disbursement;
mod lifecycle_exceptions;
mod lifecycle_step_up;
mod pay_groups;
mod payslip_component;
mod payslip_draft;
mod professional_release;
mod provisional_settlement;
mod reference;
mod retro;
mod run_calculation;
pub use run_calculation::OVERTIME_CHECKS;
mod run_detail;
mod runs_query;
mod self_service;

pub(crate) use access::principal_from_headers;
use axum::Router;
use axum::routing::{get, post};
use console_payroll_adapter_postgres::PgPayrollStore;
use console_platform_auth::{JwtVerifier, PasskeyService};
pub(crate) use runs_query::list_runs_page;

pub const PAYROLL_REFERENCE_RATES_PATH: &str = "/api/v1/payroll/reference/rates";
pub const PAYROLL_RUNS_PATH: &str = "/api/v1/payroll/runs";
pub const PAYROLL_RUN_PREVIEW_PATH: &str = "/api/v1/payroll/runs/preview";
pub const PAYROLL_RUN_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}";
pub const PAYROLL_MY_ANNUAL_PATH: &str = "/api/v1/payroll/payslips/me/annual";
pub const PAYROLL_MY_PAYSLIPS_PATH: &str = "/api/v1/payroll/payslips/me";
pub const PAYROLL_RUN_CLOSE_PREFLIGHT_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/close-preflight";
pub const PAYROLL_RUN_CLOSE_ATTENDANCE_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/close-attendance";
pub const PAYROLL_RUN_CALCULATE_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/calculate";
pub const PAYROLL_RUN_VERIFY_SOURCES_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/wage-sources";
pub const PAYROLL_RUN_EXCEPTIONS_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/exceptions";
pub const PAYROLL_RUN_EXCEPTIONS_RESOLVE_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/exceptions/resolve";
pub const PAYROLL_RUN_EXCEPTION_RESOLVE_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/exceptions/{exception_id}/resolve";
pub const PAYROLL_RUN_FIRST_MONTH_PENSION_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/first-month-pension";
pub const PAYROLL_RUN_SUBMIT_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/submit";
pub const PAYROLL_RUN_DECISION_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/decision";
pub const PAYROLL_RUN_WITHDRAW_PATH_TEMPLATE: &str = "/api/v1/payroll/runs/{id}/withdraw";
pub const PAYROLL_RUN_SCHEDULE_DISBURSEMENT_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/schedule-disbursement";
pub const PAYROLL_RUN_DISBURSEMENT_ATTEST_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/disbursement/attest";
pub const PAYROLL_RUN_ISSUE_PAYSLIPS_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/issue-payslips";
pub const PAYROLL_RUN_PAYSLIP_DELIVERY_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/payslip-delivery";
pub const PAYROLL_RUN_PROVISIONAL_SETTLEMENT_PATH_TEMPLATE: &str =
    "/api/v1/payroll/runs/{id}/provisional-settlement";

pub use exports::{
    PAYROLL_RUN_BANK_TRANSFER_EXPORT_PATH_TEMPLATE, PAYROLL_RUN_WAGE_LEDGER_PATH_TEMPLATE,
};
pub use pay_groups::PAYROLL_PAY_GROUPS_PATH;
pub const PAYROLL_PAY_GROUP_MEMBERSHIPS_PATH: &str = "/api/v1/payroll/pay-group-memberships";
pub use payslip_draft::{
    PAYROLL_EMPLOYEE_CONTRACT_WAGES_PATH_TEMPLATE, PAYROLL_EMPLOYEE_PAYSLIP_DRAFT_PATH_TEMPLATE,
};
pub use retro::PAYROLL_RUN_RETRO_ADJUSTMENTS_PATH_TEMPLATE;

pub const PAYROLL_ROUTE_PATHS: &[&str] = &[
    PAYROLL_REFERENCE_RATES_PATH,
    PAYROLL_PAY_GROUPS_PATH,
    PAYROLL_PAY_GROUP_MEMBERSHIPS_PATH,
    PAYROLL_RUNS_PATH,
    PAYROLL_RUN_PREVIEW_PATH,
    PAYROLL_RUN_PATH_TEMPLATE,
    PAYROLL_MY_PAYSLIPS_PATH,
    PAYROLL_MY_ANNUAL_PATH,
    PAYROLL_RUN_CLOSE_PREFLIGHT_PATH_TEMPLATE,
    PAYROLL_RUN_CLOSE_ATTENDANCE_PATH_TEMPLATE,
    PAYROLL_RUN_CALCULATE_PATH_TEMPLATE,
    PAYROLL_RUN_VERIFY_SOURCES_PATH_TEMPLATE,
    professional_release::PATH,
    PAYROLL_RUN_EXCEPTIONS_PATH_TEMPLATE,
    PAYROLL_RUN_EXCEPTIONS_RESOLVE_PATH_TEMPLATE,
    PAYROLL_RUN_EXCEPTION_RESOLVE_PATH_TEMPLATE,
    PAYROLL_RUN_FIRST_MONTH_PENSION_PATH_TEMPLATE,
    PAYROLL_RUN_SUBMIT_PATH_TEMPLATE,
    PAYROLL_RUN_DECISION_PATH_TEMPLATE,
    PAYROLL_RUN_WITHDRAW_PATH_TEMPLATE,
    PAYROLL_RUN_SCHEDULE_DISBURSEMENT_PATH_TEMPLATE,
    PAYROLL_RUN_DISBURSEMENT_ATTEST_PATH_TEMPLATE,
    PAYROLL_RUN_ISSUE_PAYSLIPS_PATH_TEMPLATE,
    PAYROLL_RUN_PAYSLIP_DELIVERY_PATH_TEMPLATE,
    PAYROLL_RUN_PROVISIONAL_SETTLEMENT_PATH_TEMPLATE,
    PAYROLL_RUN_RETRO_ADJUSTMENTS_PATH_TEMPLATE,
    PAYROLL_RUN_WAGE_LEDGER_PATH_TEMPLATE,
    PAYROLL_RUN_BANK_TRANSFER_EXPORT_PATH_TEMPLATE,
    PAYROLL_EMPLOYEE_PAYSLIP_DRAFT_PATH_TEMPLATE,
    PAYROLL_EMPLOYEE_CONTRACT_WAGES_PATH_TEMPLATE,
];

#[derive(Clone)]
pub struct PayrollRestState {
    store: PgPayrollStore,
    jwt_verifier: Option<JwtVerifier>,
    passkey_step_up: Option<PasskeyService>,
    release_toggles: Vec<String>,
    /// Opens salary account numbers for the bank transfer file.
    account_vault: Option<std::sync::Arc<dyn console_hr_domain::import::rrn_value::RrnVault>>,
}

impl std::fmt::Debug for PayrollRestState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PayrollRestState")
            .field("has_jwt_verifier", &self.jwt_verifier.is_some())
            .finish()
    }
}

pub fn router(state: PayrollRestState) -> Router {
    let verifier = state.jwt_verifier.clone();
    let pool = state.store.pool().clone();
    let router = Router::new()
        .merge(pay_groups::router())
        .merge(professional_release::router())
        .merge(retro::router())
        .merge(exports::router())
        .route(PAYROLL_REFERENCE_RATES_PATH, get(reference::list))
        .route(PAYROLL_RUNS_PATH, get(runs_query::list_runs))
        .route(PAYROLL_RUN_PATH_TEMPLATE, get(run_detail::get_run))
        .merge(self_service::router())
        .route(
            PAYROLL_RUN_CLOSE_PREFLIGHT_PATH_TEMPLATE,
            get(lifecycle::get_close_preflight),
        )
        .route(
            PAYROLL_RUN_CLOSE_ATTENDANCE_PATH_TEMPLATE,
            post(lifecycle::close_attendance),
        )
        .route(
            PAYROLL_RUN_CALCULATE_PATH_TEMPLATE,
            post(run_calculation::calculate_run),
        )
        .route(
            PAYROLL_RUN_VERIFY_SOURCES_PATH_TEMPLATE,
            get(run_calculation::overtime_receipts).post(run_calculation::calculate_with_sources),
        )
        .route(
            PAYROLL_RUN_EXCEPTIONS_PATH_TEMPLATE,
            get(lifecycle::list_exceptions),
        )
        .route(
            PAYROLL_RUN_EXCEPTIONS_RESOLVE_PATH_TEMPLATE,
            post(lifecycle_exceptions::resolve_exceptions),
        )
        .route(
            PAYROLL_RUN_EXCEPTION_RESOLVE_PATH_TEMPLATE,
            post(lifecycle_exceptions::resolve_exception),
        )
        .route(
            PAYROLL_RUN_FIRST_MONTH_PENSION_PATH_TEMPLATE,
            post(run_calculation::first_month_pension),
        )
        .route(
            PAYROLL_RUN_SUBMIT_PATH_TEMPLATE,
            post(lifecycle::submit_run),
        )
        .route(
            PAYROLL_RUN_DECISION_PATH_TEMPLATE,
            post(lifecycle::decide_run),
        )
        .route(
            PAYROLL_RUN_WITHDRAW_PATH_TEMPLATE,
            post(lifecycle::withdraw_run),
        )
        .route(
            PAYROLL_RUN_SCHEDULE_DISBURSEMENT_PATH_TEMPLATE,
            post(lifecycle_disbursement::schedule_disbursement),
        )
        .route(
            PAYROLL_RUN_DISBURSEMENT_ATTEST_PATH_TEMPLATE,
            post(lifecycle_disbursement::attest_disbursement),
        )
        .route(
            PAYROLL_RUN_ISSUE_PAYSLIPS_PATH_TEMPLATE,
            post(lifecycle::issue_payslips),
        )
        .route(
            PAYROLL_RUN_PAYSLIP_DELIVERY_PATH_TEMPLATE,
            get(lifecycle::get_payslip_delivery),
        )
        .route(
            PAYROLL_RUN_PROVISIONAL_SETTLEMENT_PATH_TEMPLATE,
            get(provisional_settlement::get_provisional_settlement),
        )
        .route(PAYROLL_RUN_PREVIEW_PATH, get(pay_groups::preview))
        .merge(payslip_draft::routes())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            access::module_gate,
        ))
        .with_state(state);
    pay_groups::with_replay_context(router, verifier, pool)
}

pub(crate) use self_service::PageParams;
