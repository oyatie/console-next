// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave waiting for the caller's decision: the approval inbox's own pending box.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let principal = principal.clone();
    let pending = console_platform_db::with_org_conn::<_, _, crate::error::AppError>(
        pool,
        principal.org_id,
        move |tx| {
            Box::pin(async move {
                crate::approvals::leave_query::pending(tx, &principal)
                    .await
                    .map_err(|error| crate::error::AppError::Internal(error.to_string()))
            })
        },
    )
    .await
    .map_err(|error| super::super::source_failure("leave", error))?;
    let items: Vec<_> = pending
        .into_iter()
        .map(|leave| ActionInboxSourceItem {
            due: Some(leave.due()),
            due_basis: None,
            context: Some(serde_json::json!({ "leave": {
                "leave_type": leave.leave_type,
                "partial_day_period": leave.partial_day_period,
                "start_date": leave.start_date.to_string(),
                "end_date": leave.end_date.to_string(),
            } })),
            id: format!("leave:{}", leave.id),
            kind: "leave_request".to_owned(),
            ref_code: leave.document_no,
            title: leave.name.clone(),
            site: None,
            who: Some(leave.name),
            submitted: Some(leave.created_at),
            links: vec![
                link("approval_run", format!("leave:{}", leave.id)),
                link("employee", leave.subject_employee_id.to_string()),
            ],
            created_at: leave.created_at,
        })
        .collect();
    let total = items.len();
    let (items, has_more) = page_source_items(items, &query);
    Ok(ActionInboxSourcePage {
        items,
        total,
        total_is_exact: true,
        has_more,
    })
}

fn link(kind: &str, id: String) -> ActionInboxLink {
    ActionInboxLink {
        kind: kind.to_owned(),
        id,
        label: None,
    }
}
