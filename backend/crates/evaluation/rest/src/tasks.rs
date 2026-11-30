// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The register and its navigation entry use the same current reviewer decision.
pub fn my_tasks_available(principal: &Principal) -> bool {
    require_reviewer(principal).is_ok()
}

pub(super) async fn my_tasks(
    State(state): State<EvaluationRestState>,
    headers: HeaderMap,
) -> Result<Json<TaskPage>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    require_reviewer(&principal)?;
    let page = state
        .store
        .my_tasks(principal.user_id)
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(page))
}

#[cfg(test)]
mod tests {
    use super::my_tasks_available;
    use console_kernel_core::{BranchId, BranchScope, OrgId, UserId};
    use console_platform_authz::{Principal, Role};
    use std::collections::BTreeSet;

    fn member(scope: BranchScope) -> Principal {
        Principal::new(
            UserId::new(),
            OrgId::one(),
            BTreeSet::from([Role::Member]),
            scope,
        )
    }

    #[test]
    fn a_member_with_a_workplace_has_the_list_without_a_grant() {
        assert!(my_tasks_available(&member(BranchScope::single(
            BranchId::new()
        ))));
        assert!(!my_tasks_available(&member(BranchScope::none())));
        // An approved, active support session over every domain still never acts on a personal review.
        let mut support = serde_json::to_value(member(BranchScope::All)).unwrap();
        support["support"] = serde_json::json!({
            "active": true, "org_id": OrgId::one(), "operator_approved": true, "tenant_approved": true,
            "session_id": uuid::Uuid::new_v4(), "operator_label": "support", "reveal_classes": [],
            "scope": ["evaluation", "hr_basic", "org"],
        });
        let support: Principal = serde_json::from_value(support).unwrap();
        assert!(support.support.is_some());
        assert!(!my_tasks_available(&support));
    }
}
