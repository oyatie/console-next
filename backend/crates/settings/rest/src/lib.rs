//! Settings registry REST surface (BW-00).
//!
//! - `GET  /api/v1/settings[?entity=]`: every key resolved now, with its
//!   definition and scheduled rows. Cedar settings-view holders see the registry
//!   at their scope; other members see only client-required settings.
//! - `GET  /api/v1/settings/{key}/history`: stored rows with who set them, for those who may change settings.
//! - `POST /api/v1/settings/{key}`: change one key.
//! - `POST /api/v1/settings/{key}/planned/{id}/cancel`: take back a change that has not started yet.
//! - `/api/v1/reason-codes/**`: the reason-code catalog (BW-07).
//!
//! `router(state)` self-applies `with_request_context`; INTEG wires it into
//! the app (INT-6a) and registers `SETTINGS_ROUTE_PATHS` and
//! `REASON_CODES_ROUTE_PATHS`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod openapi;
pub use openapi::OPENAPI_FRAGMENT;

pub mod authz;
pub use authz::authorize_change;
pub use console_settings_application::SettingChangePlan;

pub mod approval_policy;
pub mod attestations;
mod error;
pub mod reason_codes;
mod stored;

pub use approval_policy::{
    APPROVAL_DELEGATION_REVOKE_PATH, APPROVAL_DELEGATIONS_PATH, APPROVAL_POLICIES_PATH,
    APPROVAL_POLICY_PATH, APPROVAL_POLICY_ROUTE_PATHS,
};
pub use attestations::OVERTIME_ATTESTATIONS_PATH;
pub use reason_codes::REASON_CODES_ROUTE_PATHS;
pub use stored::authorize_history;

use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use console_kernel_core::{KernelError, SettingVersionId, Timestamp};
use console_platform_auth::{JwtVerifier, MobilePasskeyStepUpEnvelope, PasskeyService};
use console_platform_authz::Principal;
use console_platform_authz::access::cedar::SETTINGS_RUNTIME_READ;
use console_platform_authz::access::{NodeKind, NodeRef};
use console_platform_request_context::{Authorization, current_audit_context};
use console_settings_adapter_postgres::{EffectiveSettings, PgSettingsStore, StepUp};
use console_settings_application::{Actor, ChangeSetting};
use console_settings_domain::SettingKey;
use error::ApiError;
use serde::Deserialize;
use uuid::Uuid;

pub const SETTINGS_PATH: &str = "/api/v1/settings";
pub const SETTING_PATH: &str = "/api/v1/settings/{key}";
pub const SETTING_HISTORY_PATH: &str = "/api/v1/settings/{key}/history";
pub const SETTING_PLANNED_CANCEL_PATH: &str = "/api/v1/settings/{key}/planned/{id}/cancel";

pub const SETTINGS_ROUTE_PATHS: &[&str] = &[
    SETTINGS_PATH,
    SETTING_PATH,
    SETTING_HISTORY_PATH,
    SETTING_PLANNED_CANCEL_PATH,
    OVERTIME_ATTESTATIONS_PATH,
    APPROVAL_POLICIES_PATH,
    APPROVAL_POLICY_PATH,
    APPROVAL_DELEGATIONS_PATH,
    APPROVAL_DELEGATION_REVOKE_PATH,
];

#[derive(Clone)]
pub struct SettingsRestState {
    store: PgSettingsStore,
    jwt_verifier: Option<JwtVerifier>,
    passkeys: Option<PasskeyService>,
    approval_policies_released: bool,
}

impl SettingsRestState {
    #[must_use]
    pub const fn new(store: PgSettingsStore, jwt_verifier: Option<JwtVerifier>) -> Self {
        Self {
            store,
            jwt_verifier,
            passkeys: None,
            approval_policies_released: false,
        }
    }

    /// Check the passkey a loosening is signed with. Without it a loosening is unavailable.
    #[must_use]
    pub fn with_passkey_step_up(mut self, passkeys: Option<PasskeyService>) -> Self {
        self.passkeys = passkeys;
        self
    }

    /// Accept approval policy and delegation writes. Off until no previous release,
    /// which cannot read a policy-planned route, still serves this database.
    #[must_use]
    pub const fn with_approval_policies_released(mut self, released: bool) -> Self {
        self.approval_policies_released = released;
        self
    }
}

pub fn router(state: SettingsRestState) -> Router {
    let verifier = state.jwt_verifier.clone();
    let pool = state.store.pool().clone();
    let router = Router::new()
        .route(SETTINGS_PATH, get(list))
        .route(SETTING_HISTORY_PATH, get(stored::history))
        .route(SETTING_PLANNED_CANCEL_PATH, post(stored::cancel))
        .merge(approval_policy::routes())
        .merge(attestations::routes())
        .merge(reason_codes::routes())
        .with_state(state.clone());
    let changes = Router::new()
        .route(SETTING_PATH, post(change))
        .with_state(state);
    console_platform_request_context::with_request_context(router, verifier.clone(), pool.clone())
        .merge(
            console_platform_request_context::with_request_context(changes, verifier, pool)
                .layer(Extension(console_platform_request_context::SupportsDryRun)),
        )
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    entity: Option<Uuid>,
}

async fn list(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<ListQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let mut listed = state
        .store
        .list_live_effective(principal.org_id, query.entity)
        .await?;
    let facts = Authorization::default()
        .load(state.store.pool(), &principal)
        .await?;
    let candidate_nodes: Vec<NodeRef> = if query.entity.is_some() {
        let mut out = Vec::new();
        for &id in &listed.resource_entities {
            for kind in [
                NodeKind::LegalEntity,
                NodeKind::Workplace,
                NodeKind::Department,
            ] {
                out.push(NodeRef { kind, id });
            }
        }
        out.push(NodeRef {
            kind: NodeKind::Tenant,
            id: *principal.org_id.as_uuid(),
        });
        out
    } else {
        vec![NodeRef {
            kind: NodeKind::Tenant,
            id: *principal.org_id.as_uuid(),
        }]
    };
    let mut can_read = false;
    let mut can_read_runtime = false;
    for node in candidate_nodes {
        can_read |= facts
            .authorize("settings::view", node)
            .map_err(|error| KernelError::internal(error.to_string()))?;
        can_read_runtime |= facts
            .authorize(SETTINGS_RUNTIME_READ, node)
            .map_err(|error| KernelError::internal(error.to_string()))?;
    }
    listed
        .items
        .retain(|item| can_read || (item.key.client_required() && can_read_runtime));
    Ok(list_response(&principal, listed))
}

fn list_response(principal: &Principal, mut listed: EffectiveSettings) -> Json<serde_json::Value> {
    let can_change = authz::can_change(principal, &listed.resource_entities);
    if !can_change {
        for row in listed.items.iter_mut().flat_map(|item| &mut item.scheduled) {
            row.set_by_name = None;
        }
    }
    Json(serde_json::json!({ "items": listed.items, "can_change": can_change }))
}

#[cfg(test)]
mod list_tests;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeRequest {
    value: serde_json::Value,
    #[serde(default, with = "time::serde::rfc3339::option")]
    effective_from: Option<Timestamp>,
    #[serde(default)]
    scope_entity_id: Option<Uuid>,
    /// Required after go-live; blank during SETUP records SETUP_ENTRY.
    #[serde(default)]
    reason_code: String,
    #[serde(default)]
    reason_note: Option<String>,
    /// The signed step-up of a loosening after go-live, bound to this key, value and scope.
    #[serde(default)]
    step_up: Option<MobilePasskeyStepUpEnvelope>,
    /// Pages of the release before sign and send only this number, which proves nothing. Accepted, so that they are told
    /// that a signature is missing.
    #[serde(default, rename = "step_up_assertion_id")]
    _step_up_assertion_id: serde::de::IgnoredAny,
    #[serde(default)]
    expected_version: Option<SettingVersionId>,
    /// Confirms the workers' consent the plan asks for with `requires.worker_consent`.
    #[serde(default)]
    worker_consent: bool,
}

#[derive(Debug, Default, Deserialize)]
struct ChangeQuery {
    #[serde(default)]
    dry_run: bool,
}

async fn change(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
    Query(query): Query<ChangeQuery>,
    Json(body): Json<ChangeRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let audit = current_audit_context()
        .ok_or_else(|| KernelError::internal("request audit context is missing"))?;
    let actor = Actor {
        org: principal.org_id,
        user: principal.user_id,
    };
    let cmd = ChangeSetting {
        key,
        scope_entity_id: body.scope_entity_id,
        value: body.value,
        effective_from: body.effective_from,
        reason_code: body.reason_code,
        reason_note: body.reason_note,
        expected_version: body.expected_version,
        worker_consent: body.worker_consent,
    };
    if query.dry_run {
        let plan = state
            .store
            .plan_setting(actor, cmd, move |facts| authorize_change(&principal, facts))
            .await?;
        tracing::info!(path = plan.path, direction = ?plan.direction, "settings change planned");
        return Ok((axum::Extension(plan.clone()), Json(plan)).into_response());
    }
    let step_up = match body.step_up {
        None => None,
        Some(envelope) => Some(StepUp {
            passkeys: state
                .passkeys
                .ok_or_else(|| KernelError::unavailable("passkey step-up is not configured"))?,
            envelope,
        }),
    };
    let view = state
        .store
        .change_setting(
            actor,
            cmd,
            step_up,
            (audit.trace, audit.request),
            move |facts| authorize_change(&principal, facts),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

fn parse_key(raw: &str) -> Result<SettingKey, ApiError> {
    raw.parse().map_err(|_| {
        ApiError::from(
            KernelError::not_found(format!("unknown setting key: {raw}"))
                .with_code("setting_unknown_key")
                .with_field("key"),
        )
    })
}
