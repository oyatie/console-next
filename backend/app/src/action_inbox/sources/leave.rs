// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave waiting for the caller's decision, which is the approval inbox's own pending box, and the caller's own
//! undecided leave: it waits for others, and what an approver asked about its days is the caller's to answer.
//! Until then the request is not the approver's turn, though they may decide at any time.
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
    let (pending, own) = console_platform_db::with_org_conn::<_, _, crate::error::AppError>(
        pool,
        principal.org_id,
        move |tx| {
            Box::pin(async move {
                let failed =
                    |error: KernelError| crate::error::AppError::Internal(error.to_string());
                let pending = crate::approvals::leave_query::pending(tx, &principal)
                    .await
                    .map_err(failed)?;
                let own = crate::approvals::leave_other_days::own(tx, &principal)
                    .await
                    .map_err(failed)?;
                Ok((pending, own))
            })
        },
    )
    .await
    .map_err(|error| super::super::source_failure("leave", error))?;
    let mut items: Vec<_> = pending
        .into_iter()
        .map(|leave| {
            let context = asked_about(&leave);
            let kind = if leave.answer_awaited {
                "leave_answer_waiting"
            } else {
                "leave_request"
            };
            ActionInboxSourceItem {
                links: vec![
                    link("approval_run", format!("leave:{}", leave.id)),
                    link("employee", leave.subject_employee_id.to_string()),
                ],
                who: leave.answer_awaited.then(|| leave.name.clone()),
                ..item(kind, leave.name.clone(), &leave, context, leave.created_at)
            }
        })
        .collect();
    for own in own {
        let leave = &own.leave;
        let mine = |kind, title, context, at| ActionInboxSourceItem {
            links: vec![link("my_leave", leave.id.to_string())],
            ..item(kind, title, leave, context, at)
        };
        items.push(mine(
            "leave_waiting",
            leave.name.clone(),
            days(leave),
            leave.created_at,
        ));
        if let (Some(at), Some(asked)) = (own.asked_at, leave.question()) {
            let title = asked["asked_by"].as_str().unwrap_or(&leave.document_no);
            let context = asked_about(leave);
            items.push(mine("leave_other_days", title.to_owned(), context, at));
        }
    }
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

/// Its days, and what was asked about them until the applicant answers.
fn asked_about(leave: &PendingLeave) -> serde_json::Value {
    let mut context = days(leave);
    if let Some(asked) = leave.question() {
        context["other_days"] = asked.clone();
    }
    context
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
        // One id whoever's turn it is, so that an open pane stays on the request.
        id: match kind {
            "leave_request" | "leave_answer_waiting" => format!("leave:{}", leave.id),
            _ => format!("{kind}:{}", leave.id),
        },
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
