// SPDX-License-Identifier: LicenseRef-Proprietary
//! REST handlers for `/api/v1/approval-policies` and `/api/v1/approval-delegations`.

use crate::SettingsRestState;
use crate::error::ApiError;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use console_platform_authz::access::{NodeKind, NodeRef, parse_action_group};
use console_platform_request_context::{Authorization, current_audit_context};
use console_settings_adapter_postgres::{
    create_delegation, list_active_policies, list_delegations, revoke_delegation,
    save_policy_version,
};
use console_settings_domain::approval_policy::{
    ApprovalDelegationInput, ApprovalDocClass, ApprovalDueMode, ApprovalPolicySpec,
    ApprovalPolicyStepSpec, ApprovalResolverKind,
};
use serde::Deserialize;
use time::Date;
use time::macros::format_description;
use uuid::Uuid;

pub const APPROVAL_POLICIES_PATH: &str = "/api/v1/approval-policies";
pub const APPROVAL_POLICY_PATH: &str = "/api/v1/approval-policies/{doc_class}";
pub const APPROVAL_DELEGATIONS_PATH: &str = "/api/v1/approval-delegations";
pub const APPROVAL_DELEGATION_REVOKE_PATH: &str = "/api/v1/approval-delegations/{id}/revoke";

pub const APPROVAL_POLICY_ROUTE_PATHS: &[&str] = &[
    APPROVAL_POLICIES_PATH,
    APPROVAL_POLICY_PATH,
    APPROVAL_DELEGATIONS_PATH,
    APPROVAL_DELEGATION_REVOKE_PATH,
];

pub fn routes() -> Router<SettingsRestState> {
    Router::new()
        .route(APPROVAL_POLICIES_PATH, get(list_policies))
        .route(APPROVAL_POLICY_PATH, put(save_policy))
        .route(
            APPROVAL_DELEGATIONS_PATH,
            get(list_delegations_handler).post(create_delegation_handler),
        )
        .route(
            APPROVAL_DELEGATION_REVOKE_PATH,
            post(revoke_delegation_handler),
        )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavePolicyRequest {
    due_mode: ApprovalDueMode,
    default_step_business_days: i32,
    allow_return: bool,
    allow_delegation: bool,
    #[serde(default)]
    steps: Vec<ApprovalPolicyStepSpec>,
    /// The version the editor opened; omitted, the save replaces whatever is active.
    #[serde(default)]
    expected_version: Option<i32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateDelegationRequest {
    #[serde(default)]
    delegator_user_id: Option<Uuid>,
    delegate_user_id: Uuid,
    #[serde(default)]
    doc_classes: Option<Vec<ApprovalDocClass>>,
    valid_from: String,
    valid_to: String,
    #[serde(default)]
    reason: Option<String>,
}

async fn policy_access(
    state: &SettingsRestState,
    principal: &Principal,
) -> Result<(bool, bool), KernelError> {
    if principal.is_tenant_ops {
        return Ok((true, true));
    }
    let facts = Authorization::default()
        .load(state.store.pool(), principal)
        .await?;
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *principal.org_id.as_uuid(),
    };
    let can_edit = facts
        .authorize("settings::edit", tenant)
        .map_err(|e| KernelError::internal(e.to_string()))?;
    let can_manage = can_edit || crate::authz::can_change(principal, &[]);
    let can_view = can_manage
        || facts
            .authorize("settings::view", tenant)
            .map_err(|e| KernelError::internal(e.to_string()))?;
    Ok((can_view, can_manage))
}

fn require_released(state: &SettingsRestState) -> Result<(), KernelError> {
    if state.approval_policies_released {
        return Ok(());
    }
    Err(
        KernelError::forbidden("approval policies and delegations are not released yet")
            .with_code("feature_not_released"),
    )
}

/// A grant-holder step names an Access action group the catalog offers, which the
/// deciding authority must hold when the step is decided.
fn require_known_grants(steps: &[ApprovalPolicyStepSpec]) -> Result<(), KernelError> {
    let unknown = steps.iter().any(|step| {
        step.resolver_kind == ApprovalResolverKind::GrantHolder
            && step
                .role_key
                .as_deref()
                .is_none_or(|key| parse_action_group(key.trim()).is_none())
    });
    if unknown {
        return Err(KernelError::validation(
            "a grant-holder step names an access grant as domain::level, such as pay::approve",
        )
        .with_code("approval_policy_grant_unknown")
        .with_field("steps"));
    }
    Ok(())
}

fn parse_iso_date(raw: &str, field: &'static str) -> Result<Date, KernelError> {
    Date::parse(raw.trim(), format_description!("[year]-[month]-[day]")).map_err(|_| {
        KernelError::validation(format!("{field} must be YYYY-MM-DD"))
            .with_code("approval_delegation_date_invalid")
            .with_field(field)
    })
}

async fn list_policies(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
) -> Result<impl IntoResponse, ApiError> {
    let (can_view, can_manage) = policy_access(&state, &principal).await?;
    if !can_view {
        return Err(KernelError::forbidden("not authorized to view approval policies").into());
    }
    let items = list_active_policies(state.store.pool(), principal.org_id).await?;
    Ok(Json(serde_json::json!({
        "items": items,
        "can_manage": can_manage,
    })))
}

async fn save_policy(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
    Path(doc_class_raw): Path<String>,
    Json(body): Json<SavePolicyRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let audit = current_audit_context()
        .ok_or_else(|| KernelError::internal("request audit context is missing"))?;
    require_released(&state)?;
    if !policy_access(&state, &principal).await?.1 {
        return Err(KernelError::forbidden("not authorized to manage approval policies").into());
    }
    let doc_class: ApprovalDocClass = doc_class_raw.parse()?;
    require_known_grants(&body.steps)?;
    let spec = ApprovalPolicySpec {
        doc_class,
        due_mode: body.due_mode,
        default_step_business_days: body.default_step_business_days,
        allow_return: body.allow_return,
        allow_delegation: body.allow_delegation,
        steps: body.steps,
    };
    let saved = save_policy_version(
        state.store.pool(),
        principal.org_id,
        principal.user_id,
        spec,
        body.expected_version,
        (audit.trace, audit.request),
    )
    .await?;
    Ok((StatusCode::OK, Json(saved)))
}

async fn list_delegations_handler(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
) -> Result<impl IntoResponse, ApiError> {
    let (_, can_manage) = policy_access(&state, &principal).await?;
    let scope_user = (!can_manage).then_some(principal.user_id);
    let listed = list_delegations(state.store.pool(), principal.org_id, scope_user).await?;
    Ok(Json(serde_json::json!({
        "items": listed.items,
        "can_manage": can_manage,
        "max_days": listed.max_days,
    })))
}

async fn create_delegation_handler(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
    Json(body): Json<CreateDelegationRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let audit = current_audit_context()
        .ok_or_else(|| KernelError::internal("request audit context is missing"))?;
    require_released(&state)?;
    // Only the delegator hands over their own approval authority; the store refuses
    // anyone else with approval_delegation_not_delegator.
    let delegator_user_id = body
        .delegator_user_id
        .unwrap_or_else(|| *principal.user_id.as_uuid());
    let valid_from = parse_iso_date(&body.valid_from, "valid_from")?;
    let valid_to = parse_iso_date(&body.valid_to, "valid_to")?;
    let created = create_delegation(
        state.store.pool(),
        principal.org_id,
        principal.user_id,
        ApprovalDelegationInput {
            delegator_user_id,
            delegate_user_id: body.delegate_user_id,
            doc_classes: body.doc_classes,
            valid_from,
            valid_to,
            reason: body.reason.unwrap_or_default(),
        },
        (audit.trace, audit.request),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn revoke_delegation_handler(
    State(state): State<SettingsRestState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, ApiError> {
    let audit = current_audit_context()
        .ok_or_else(|| KernelError::internal("request audit context is missing"))?;
    let (_, can_manage) = policy_access(&state, &principal).await?;
    let revoked = revoke_delegation(
        state.store.pool(),
        principal.org_id,
        principal.user_id,
        id,
        can_manage,
        (audit.trace, audit.request),
    )
    .await?;
    Ok(Json(revoked))
}
