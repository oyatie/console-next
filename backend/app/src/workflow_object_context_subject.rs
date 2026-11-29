// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub(super) async fn resolve_subject_branch(
    tx: &mut Transaction<'_, Postgres>,
    object_type: WorkflowObjectKind,
    object_id: Uuid,
) -> Result<Option<Option<BranchId>>, WorkflowObjectContextError> {
    let branch_id: Option<Option<Uuid>> = match object_type {
        WorkflowObjectKind::WorkOrder => {
            sqlx::query_scalar("SELECT branch_id FROM work_orders WHERE id = $1")
                .bind(object_id)
                .fetch_optional(tx.as_mut())
                .await?
        }
        WorkflowObjectKind::SupportTicket => {
            sqlx::query_scalar("SELECT branch_id FROM support_tickets WHERE id = $1")
                .bind(object_id)
                .fetch_optional(tx.as_mut())
                .await?
        }
    };
    Ok(branch_id.map(|branch| branch.map(BranchId::from_uuid)))
}

/// Subject authorization is computed after loading the actual source branch.
/// `authorize` intersects the principal's live branch scope with any custom
/// grant's branch scope, so an A-only grant cannot read a B subject.
pub(super) fn subject_authorized(
    principal: &Principal,
    object_type: WorkflowObjectKind,
    branch: Option<BranchId>,
) -> bool {
    let feature = match object_type {
        WorkflowObjectKind::WorkOrder => Feature::WorkOrderReadAll,
        WorkflowObjectKind::SupportTicket => Feature::Login,
    };
    match branch {
        Some(branch) => authorize(principal, Action::new(feature), branch).is_ok(),
        // A nullable support-ticket branch is tenant-wide. It is deliberately
        // unavailable to a branch-scoped caller, even if a Login grant itself
        // names an individual branch.
        None => {
            principal.branch_scope == BranchScope::All
                && (principal
                    .roles
                    .iter()
                    .any(|role| permission_for(*role, feature) == PermissionLevel::Allow)
                    || principal.effective_feature_grants.iter().any(|grant| {
                        grant.feature == feature
                            && grant.permission == PermissionLevel::Allow
                            && grant.branch_scope == BranchScope::All
                    }))
        }
    }
}
