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

/// Resolve the permitted audience against the persisted branch. A branchless
/// subject is visible only when that audience spans the tenant.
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
        Some(branch) => console_platform_authz::permit_branch(principal, feature, branch).is_ok(),
        None => console_platform_authz::feature_branches(principal, &[feature])
            .is_ok_and(|branches| branches.is_all()),
    }
}
