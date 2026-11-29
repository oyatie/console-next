// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{BranchId, KernelError};
use console_platform_authz::{
    Action, AuthorizationRequest, AuthorizationResource, Feature, Principal, RlsScopeProof,
};
use console_workflow_runtime::{
    WAITING_COMPLETION_DOMAIN, build_guard_request, guard, workflow_coexistence_entry,
};
use std::str::FromStr;
pub(crate) const WORKFLOW_AUTHORITY_ROLE_KEYS: [&str; 4] =
    ["hr_reviewer", "manager_approver", "executive", "admin"];

/// How a principal can "hold" a human-task `assignee_role_key` (security M3).
pub(crate) enum RoleKeyKind {
    /// Held when the principal passes the guard for this legacy feature key —
    /// the same matrix guard `guard_policy`/`task_visible` already use.
    Authority(&'static str),
    /// Held only by the run's initiator (`workflow_runs.initiated_by == me`), a
    /// fact the feature matrix cannot express. The task still carries a broad
    /// policy (e.g. `approval_finalize`), so ownership — not policy — is the
    /// addressee boundary.
    Ownership,
}

/// Classify a human-task `assignee_role_key` (security M3). Authority keys reuse
/// the matrix guard; ownership keys bind to the run initiator. An unknown key is
/// held by no one (fail closed) — it surfaces only when claimed.
///
/// `receipt_subject` has no per-user binding column yet
/// (`workflow_waiting_tasks.assignee_user_id` is never written on insert), so it
/// cannot be scoped to its subject — it is left unclassified (deny) until a
/// subject column exists. In-scope templates use only
/// hr_reviewer/manager_approver/initiator.
pub(crate) fn classify_role_key(role_key: &str) -> Option<RoleKeyKind> {
    if WORKFLOW_AUTHORITY_ROLE_KEYS.contains(&role_key) {
        return Some(RoleKeyKind::Authority("completion_review"));
    }
    match role_key {
        "initiator" => Some(RoleKeyKind::Ownership),
        _ => None,
    }
}

/// Whether the principal passes the legacy guard for a bare feature capability
/// (security M3), reusing the exact `build_guard_request`/`guard` path
/// `task_visible` uses — no concrete resource, since role membership is a
/// capability question, not a per-object one.
pub(crate) fn principal_holds_feature(
    principal: &Principal,
    org: console_kernel_core::OrgId,
    branch: Option<BranchId>,
    feature_key: &str,
) -> bool {
    let Ok(feature) = Feature::from_str(feature_key) else {
        return false;
    };
    let Ok(request) = spine_guard_request(
        principal,
        feature_key,
        org,
        branch,
        "workflow_run",
        "role_membership",
        WAITING_COMPLETION_DOMAIN,
    ) else {
        return false;
    };
    let entry = workflow_coexistence_entry(
        "workflow.waiting_task.role_membership",
        WAITING_COMPLETION_DOMAIN,
        feature,
        "workflow_run".to_owned(),
    );
    guard(&request, &entry).is_allowed()
}

/// The authority role keys this principal holds (security M3), for the personal
/// inbox's OPEN-task filter (`assignee_role_key = ANY(...)`).
pub(crate) fn held_authority_role_keys(
    principal: &Principal,
    org: console_kernel_core::OrgId,
    branch: Option<BranchId>,
) -> Vec<String> {
    WORKFLOW_AUTHORITY_ROLE_KEYS
        .iter()
        .filter(|role_key| match classify_role_key(role_key) {
            Some(RoleKeyKind::Authority(feature)) => {
                principal_holds_feature(principal, org, branch, feature)
            }
            _ => false,
        })
        .map(|role_key| (*role_key).to_owned())
        .collect()
}

pub(crate) fn spine_guard_request(
    principal: &Principal,
    required_policy: &str,
    org: console_kernel_core::OrgId,
    branch: Option<BranchId>,
    resource_type: &str,
    object_id: &str,
    domain: &str,
) -> Result<AuthorizationRequest, KernelError> {
    let Some(branch) = branch else {
        let feature = Feature::from_str(required_policy)?;
        let resource = AuthorizationResource::branchless(org, resource_type.to_owned())
            .with_resource_id(object_id.to_owned());
        return Ok(
            AuthorizationRequest::new(principal.clone(), Action::new(feature), resource)
                .with_policy_domain(domain.to_owned())
                .with_rls_scope_proof(RlsScopeProof::runtime_role_guc(org)),
        );
    };
    build_guard_request(
        principal,
        required_policy,
        org,
        branch,
        resource_type,
        object_id,
        domain,
    )
}
