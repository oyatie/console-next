//! Governance REST API — override / four-eyes / lifecycle-config console
//! surface plus a §16 gate-chain preflight (status only, never commits).
//!
//! `router(state)` self-applies `with_request_context`, matching every other
//! domain rest crate; `build_router` merges it alongside the rest.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod errors;
mod openapi;
pub use openapi::OPENAPI_FRAGMENT;

use axum::extract::{Extension, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use console_governance_adapter_postgres::{LifecyclePreflightQuery, PgGovernanceStore};
use console_governance_application::{
    ApprovalDecision, ConfigureTransitionCommand, CreateApprovalCommand,
    DecidePendingApprovalCommand, OpenOverrideCommand,
};
use console_governance_domain::{
    GateChainConfig, GateChainOutcome, LifecycleState, TransitionRequirements,
};
use console_kernel_core::TraceContext;
use console_platform_auth::JwtVerifier;
use console_platform_authz::{Action, Feature, Principal, authorize_org_wide};
use errors::RestError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone)]
pub struct GovernanceRestState {
    pub(crate) store: PgGovernanceStore,
    pub(crate) jwt_verifier: Option<JwtVerifier>,
}

impl GovernanceRestState {
    #[must_use]
    pub fn new(store: PgGovernanceStore, jwt_verifier: Option<JwtVerifier>) -> Self {
        Self {
            store,
            jwt_verifier,
        }
    }
}

pub const GOVERNANCE_OVERRIDES_PATH: &str = "/api/v1/governance/overrides";
pub const GOVERNANCE_APPROVALS_PATH: &str = "/api/v1/governance/approvals";
pub const GOVERNANCE_APPROVALS_DECIDE_PATH: &str = "/api/v1/governance/approvals/decide";
pub const GOVERNANCE_LIFECYCLE_TRANSITIONS_PATH: &str = "/api/v1/governance/lifecycle/transitions";
pub const GOVERNANCE_LIFECYCLE_PREFLIGHT_PATH: &str = "/api/v1/governance/lifecycle/preflight";

pub const GOVERNANCE_ROUTE_PATHS: &[&str] = &[
    GOVERNANCE_OVERRIDES_PATH,
    GOVERNANCE_APPROVALS_PATH,
    GOVERNANCE_APPROVALS_DECIDE_PATH,
    GOVERNANCE_LIFECYCLE_TRANSITIONS_PATH,
    GOVERNANCE_LIFECYCLE_PREFLIGHT_PATH,
];

pub fn router(state: GovernanceRestState) -> Router {
    let verifier = state.jwt_verifier.clone();
    let pool = state.store.pool().clone();
    let router = Router::new()
        .route(GOVERNANCE_OVERRIDES_PATH, post(open_override))
        .route(GOVERNANCE_APPROVALS_PATH, post(create_approval))
        .route(GOVERNANCE_APPROVALS_DECIDE_PATH, post(decide_approval))
        .route(
            GOVERNANCE_LIFECYCLE_TRANSITIONS_PATH,
            post(configure_transition),
        )
        .route(
            GOVERNANCE_LIFECYCLE_PREFLIGHT_PATH,
            post(lifecycle_preflight),
        )
        .with_state(state);
    console_platform_request_context::with_request_context(router, verifier, pool)
}

// ---------------------------------------------------------------------------
// Request / response payloads
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct OpenOverrideRequest {
    target_type: String,
    target_id: Uuid,
    reason: String,
    before_snapshot: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct CreateApprovalRequest {
    request_ref: Uuid,
    kind: String,
    /// The object this approval is FOR — a gate binds the approval to the action's
    /// target so it can never satisfy a gate for a different object. `None` for
    /// create-style actions with no pre-existing target.
    #[serde(default)]
    target_ref: Option<Uuid>,
    #[serde(default = "empty_object")]
    payload_summary: serde_json::Value,
}

fn empty_object() -> serde_json::Value {
    serde_json::json!({})
}

#[derive(Debug, Serialize)]
struct PreflightResponse {
    /// `false` when the edge is not configured for this object type — an
    /// unconfigured edge is denied (fail-closed), even if the base FSM allows it.
    configured: bool,
    config: GateChainConfig,
    outcome: GateChainOutcome,
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn open_override(
    State(state): State<GovernanceRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Json(body): Json<OpenOverrideRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = authorize_governance(&state, principal, &headers).await?;
    let summary = state
        .store
        .open_override(OpenOverrideCommand {
            actor: principal.user_id,
            target_type: body.target_type,
            target_id: body.target_id,
            reason: body.reason,
            before_snapshot: body.before_snapshot,
            trace: TraceContext::generate(),
            occurred_at: time::OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok((StatusCode::CREATED, Json(summary)))
}

async fn create_approval(
    State(state): State<GovernanceRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Json(body): Json<CreateApprovalRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = authorize_governance(&state, principal, &headers).await?;
    let summary = state
        .store
        .create_approval(CreateApprovalCommand {
            requester: principal.user_id,
            request_ref: body.request_ref,
            kind: body.kind,
            target_ref: body.target_ref,
            payload_summary: body.payload_summary,
            trace: TraceContext::generate(),
            occurred_at: time::OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok((StatusCode::CREATED, Json(summary)))
}

async fn decide_approval(
    State(state): State<GovernanceRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Json(body): Json<DecideApprovalRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = authorize_governance(&state, principal, &headers).await?;
    let summary = state
        .store
        .decide_pending_approval(DecidePendingApprovalCommand {
            approver: principal.user_id,
            request_ref: body.request_ref,
            kind: body.kind,
            decision: body.decision.into(),
            trace: TraceContext::generate(),
            occurred_at: time::OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok((StatusCode::CREATED, Json(summary)))
}

async fn configure_transition(
    State(state): State<GovernanceRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Json(body): Json<ConfigureTransitionRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = authorize_governance(&state, principal, &headers).await?;
    let config = state
        .store
        .configure_transition(ConfigureTransitionCommand {
            actor: principal.user_id,
            object_type_id: body.object_type_id,
            from_state: body.from_state,
            to_state: body.to_state,
            requirements: TransitionRequirements {
                requires_reason: body.requires_reason,
                requires_four_eyes: body.requires_four_eyes,
                requires_checklist: body.requires_checklist,
            },
            trace: TraceContext::generate(),
            occurred_at: time::OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok((StatusCode::CREATED, Json(config)))
}

async fn lifecycle_preflight(
    State(state): State<GovernanceRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Json(body): Json<PreflightRequest>,
) -> Result<impl IntoResponse, RestError> {
    let _ = authorize_governance(&state, principal, &headers).await?;
    // The whole preflight — base-FSM check, configured requirements, four-eyes
    // peek, gate chain — lives in the store, so the zero-row-delta non-mutation
    // test exercises this exact code rather than a copy of it.
    let preflight = state
        .store
        .lifecycle_preflight(LifecyclePreflightQuery {
            object_type_id: body.object_type_id,
            from_state: body.from_state,
            to_state: body.to_state,
            authority_allow: body.authority_allow,
            checklist_all_acknowledged: body.checklist_all_acknowledged,
            four_eyes_request_ref: body.four_eyes_request_ref,
            egress_cleared: body.egress_cleared,
        })
        .await
        .map_err(RestError::from_store)?;

    Ok(Json(PreflightResponse {
        configured: preflight.configured,
        config: preflight.config,
        outcome: preflight.outcome,
    }))
}

// ---------------------------------------------------------------------------
// Auth + request-context error mapping
// ---------------------------------------------------------------------------

async fn authorize_governance(
    state: &GovernanceRestState,
    principal: Option<Extension<Principal>>,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let principal = match principal {
        Some(Extension(principal)) => principal,
        None => principal_from_headers(state, headers).await?,
    };
    authorize_org_wide(&principal, Action::new(Feature::RoleManage))
        .map_err(RestError::from_kernel)?;
    Ok(principal)
}

async fn principal_from_headers(
    state: &GovernanceRestState,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let verifier = state.jwt_verifier.as_ref().ok_or_else(|| {
        RestError::unavailable("JWT verification is not configured for governance API")
    })?;
    console_platform_request_context::resolve_principal(verifier, state.store.pool(), headers)
        .await
        .map_err(rest_error_from_request_context)
}

fn rest_error_from_request_context(
    err: console_platform_request_context::RequestContextError,
) -> RestError {
    use console_platform_request_context::RequestContextError as E;
    match err {
        E::VerifierUnavailable => {
            RestError::unavailable("JWT verification is not configured for governance API")
        }
        E::WrongTokenTier => RestError::unauthorized("token tier is not valid for this route"),
        E::AccessScope(error) => RestError::from_kernel(error),
        E::BranchScope(message) | E::EffectivePolicy(message) => RestError::internal(message),
        E::MissingOrg => RestError::internal("no tenant context is bound to the current request"),
        E::MissingBearer => RestError::unauthorized("missing or malformed bearer token"),
        E::InvalidToken => RestError::unauthorized("invalid bearer token"),
        E::InvalidClaim(message) => {
            RestError::unauthorized(format!("token claim is invalid: {message}"))
        }
    }
}

#[cfg(test)]
#[path = "lib_unknown_fields.rs"]
mod unknown_fields_tests;

mod request_bodies;
use request_bodies::*;
