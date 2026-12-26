// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave waiting for the caller's decision, which is the approval inbox's own pending box, and the caller's own
//! leave whose days an approver asked about.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use time::OffsetDateTime;

use crate::approvals::leave_query::PendingLeave;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let principal = principal.clone();
    let (pending, asked) = console_platform_db::with_org_conn::<_, _, crate::error::AppError>(
        pool,
        principal.org_id,
        move |tx| {
            Box::pin(async move {
                let failed =
                    |error: KernelError| crate::error::AppError::Internal(error.to_string());
                let pending = crate::approvals::leave_query::pending(tx, &principal)
                    .await
                    .map_err(failed)?;
                let asked = crate::approvals::leave_other_days::asked(tx, &principal)
                    .await
                    .map_err(failed)?;
                Ok((pending, asked))
            })
        },
    )
    .await
    .map_err(|error| super::super::source_failure("leave", error))?;
    let mut items: Vec<_> = pending
        .into_iter()
        .map(|leave| {
            let context = days(&leave);
            ActionInboxSourceItem {
                links: vec![
                    link("approval_run", format!("leave:{}", leave.id)),
                    link("employee", leave.subject_employee_id.to_string()),
                ],
                who: Some(leave.name.clone()),
                ..item(
                    "leave_request",
                    leave.name.clone(),
                    &leave,
                    context,
                    leave.created_at,
                )
            }
        })
        .collect();
    items.extend(asked.into_iter().map(|asked| {
        let mut context = days(&asked.leave);
        context["other_days"] = asked.other_days.0;
        let asker = context["other_days"]["asked_by"].as_str();
        let title = asker.unwrap_or(&asked.leave.document_no).to_owned();
        ActionInboxSourceItem {
            links: vec![link("my_leave", asked.leave.id.to_string())],
            ..item(
                "leave_other_days",
                title,
                &asked.leave,
                context,
                asked.asked_at,
            )
        }
    }));
    let total = items.len();
    let (items, has_more) = page_source_items(items, &query);
    Ok(ActionInboxSourcePage {
        items,
        total,
        total_is_exact: true,
        has_more,
    })
}

fn days(leave: &PendingLeave) -> serde_json::Value {
    serde_json::json!({
        "leave_type": leave.leave_type,
        "partial_day_period": leave.partial_day_period,
        "start_date": leave.start_date.to_string(),
        "end_date": leave.end_date.to_string(),
    })
}

fn item(
    kind: &str,
    title: String,
    leave: &PendingLeave,
    context: serde_json::Value,
    at: OffsetDateTime,
) -> ActionInboxSourceItem {
    ActionInboxSourceItem {
        due: Some(leave.due()),
        due_basis: None,
        context: Some(serde_json::json!({ "leave": context })),
        id: format!(
            "{}:{}",
            if kind == "leave_request" {
                "leave"
            } else {
                kind
            },
            leave.id
        ),
        kind: kind.to_owned(),
        ref_code: leave.document_no.clone(),
        title,
        site: None,
        who: None,
        submitted: Some(at),
        links: Vec::new(),
        created_at: at,
    }
}

fn link(kind: &str, id: String) -> ActionInboxLink {
    ActionInboxLink {
        kind: kind.to_owned(),
        id,
        label: None,
    }
}
