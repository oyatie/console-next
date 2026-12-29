//! `console-app` composition root.
//!
//! This crate owns the process boundary: 12-factor configuration, health and
//! readiness endpoints, telemetry, database dependency wiring, and graceful
//! shutdown. Domain behavior lands in narrower crates and is composed here.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod action_inbox;
mod approvals;
mod audit_chain_signer;
pub mod cedar_parity;
#[cfg(all(feature = "dev-auth", not(debug_assertions)))]
compile_error!("the dev-auth feature is forbidden in non-development builds");

#[path = "hr/bank_vault.rs"]
mod bank_vault;
mod coldstart_guard;
#[cfg(feature = "calendar")]
mod collaboration;
#[cfg(feature = "full")]
mod console_telemetry;
pub mod crypto_reseal;
mod crypto_reseal_cli;
pub mod crypto_reseal_rotation;
mod entity_wiring;
mod error_i18n;
#[cfg(feature = "facilities")]
mod facilities_schedule;
mod hr;
mod import_resume_schedule;
pub mod lifecycle;
mod lifecycle_schedule;
/// Scheduled org changes, `pub` for the clock-injected tests (org-02).
pub mod org_change_schedule;
#[path = "hr/rrn_vault_tenant.rs"]
pub(crate) mod rrn_vault_tenant;
/// Scheduled lifecycle events runner, `pub` for the clock-injected tests.
pub use hr::apply_due_lifecycle_events;
pub use hr::rrn_vault::EnvRrnVault;
pub use wiring::bank_sole_holder::PgBankSoleHolderPort;
pub use wiring::realtime::realtime_hub;
mod audit_api;
mod config;
mod error;
mod http;
#[cfg(feature = "mail")]
pub mod mail_cipher;
#[cfg(feature = "mail")]
mod mail_sync;
#[cfg(feature = "workspace")]
pub mod objects;
#[cfg(feature = "office")]
pub mod office;
mod own_record;
mod privacy;
#[cfg(feature = "recruiting")]
mod recruiting_hire;
/// The log fixture the integration tests share, mounted once for the unit tests that read it. Plain unit
/// tests use its log capture and the database-backed ones its VictoriaLogs store, so a build uses part of it.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../tests/support/reference_logs.rs"]
mod reference_logs;
pub mod requests;
mod routes;
mod run;
mod spa;
mod state;
mod telemetry;
mod wiring;
#[cfg(feature = "workspace")]
mod workbench;
#[cfg(feature = "workspace")]
mod workbench_native;
#[cfg(any(feature = "workspace", feature = "workorder"))]
mod workflow_authority;
#[cfg(feature = "workorder")]
mod workflow_drain;
#[cfg(any(feature = "workspace", feature = "workorder"))]
mod workflow_object_context;
#[cfg(feature = "workspace")]
pub mod workflow_schedules;
#[cfg(feature = "workspace")]
mod workflow_studio;
// --- lane: UX-R2 ENDS ---
mod registration_check_schedule;
mod workplace_close_schedule;

pub use crate::audit_api::AUDIT_ATTESTATION_ROUTE_PATH;
pub use crate::audit_api::AUDIT_EXPORT_ROUTE_PATH;
pub use crate::audit_api::AUDIT_ROUTE_PATH;
pub use crate::audit_api::AUDIT_ROUTE_PATHS;
pub use crate::config::AppConfig;
pub use crate::config::AppLinksConfig;
pub use crate::config::auth::JwtVerifierConfig;
pub use crate::config::ops_cockpit::{
    OpsCockpitConfig, validate_bundle_dir as validate_ops_bundle_dir,
};
pub use crate::config::role::AppRole;
pub use crate::crypto_reseal_cli::run_crypto_cli;
pub use crate::error::AppError;
pub use crate::http::metrics::install_metrics_recorder;
pub use crate::http::release_gate::{GATED_ROUTES, RELEASE_GATE_CODE};
pub use crate::routes::build_router;
pub use crate::run::healthcheck::healthcheck;
use crate::run::migrate::MIGRATOR;
pub use crate::run::migrate::run_migrations;
pub use crate::run::ops_cockpit::run as run_ops_cockpit;
pub use crate::run::ops_cockpit_http::build_ops_router;
pub use crate::run::schema_check::run_schema_check;
pub use crate::run::serve::assert_no_dev_auth_personas;
pub use crate::run::serve::serve;
pub use crate::state::AppState;
pub use crate::state::DatabaseDependency;
pub use crate::telemetry::TelemetryGuard;
pub use crate::telemetry::init_tracing;

pub use routes::surfaces::{CONFIGURED_ROUTE_SURFACES, ConfiguredRouteSurface};

mod schema_install;

pub use http::support_reference::OPERATIONS as SUPPORT_REFERENCE_ROUTE_OPERATIONS;
