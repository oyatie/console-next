// SPDX-License-Identifier: LicenseRef-Proprietary
//! A phone reported lost from the sign-in page, for whoever may reset that login after checking with the person.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_kernel_core::KernelError;
use console_platform_authz::{
    Principal, account_scope, authorize_account_management, custom_role_features_tx,
    manages_account_tx,
};
use console_platform_db::DbError;
use console_platform_provisioning::{MOST_OPEN, open_lost_phone_reports_tx};

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    if authorize_account_management(principal).is_err() {
        return Ok(super::super::empty_source_page());
    }
    let (org, caller, now) = (principal.org_id, *principal.user_id.as_uuid(), query.now);
    let is_holder = principal.is_tenant_ops;
    let scope = account_scope(principal);
    let (open, full) = console_platform_db::with_org_conn::<_, _, DbError>(pool, org, move |tx| {
        Box::pin(async move {
            let mut open = Vec::new();
            let reports = open_lost_phone_reports_tx(tx, org, now).await?;
            let full = (reports.len() >= MOST_OPEN).then(|| reports.last().map(|r| r.reported_at));
            let failed = |e: KernelError| DbError::Sqlx(sqlx::Error::Protocol(e.message));
            for report in reports {
                // The same questions as the reset itself: only who may act on a report is told of it.
                if (is_holder || !report.ops_holder)
                    && manages_account_tx(tx, org, &scope, report.user_id)
                        .await
                        .map_err(failed)?
                    && (scope.is_all()
                        || custom_role_features_tx(tx, org, report.user_id)
                            .await
                            .map_err(failed)?
                            .is_empty())
                {
                    open.push(report);
                }
            }
            Ok((open, full.flatten()))
        })
    })
    .await
    .map_err(|error| super::super::source_failure("lost_phone", error))?;
    let mut items: Vec<_> = open
        .into_iter()
        // Nobody resets their own sign-in: a colleague does.
        .filter(|r| r.user_id != caller && r.reported_at <= query.as_of)
        .map(|r| {
            let (kind, id) = match r.employee_id {
                Some(employee) => ("employee", employee),
                None => ("user", r.user_id),
            };
            ActionInboxSourceItem {
                id: format!("lost_phone:{}", r.user_id),
                kind: "lost_phone".into(),
                ref_code: String::new(),
                title: r.display_name,
                site: None,
                who: None,
                due: None,
                due_basis: None,
                submitted: Some(r.reported_at),
                created_at: r.reported_at,
                context: None,
                links: vec![ActionInboxLink {
                    kind: kind.into(),
                    id: id.to_string(),
                    label: None,
                }],
            }
        })
        .collect();
    // Further reports are dropped, so whoever hands out logins is told that these are not all.
    if let Some(last) = full.filter(|last| *last <= query.as_of) {
        items.push(ActionInboxSourceItem {
            // No account has the nil id; the inbox pages only over ids of this shape.
            id: format!("lost_phone:{}", uuid::Uuid::nil()),
            kind: "lost_phone".into(),
            ref_code: String::new(),
            title: format!("{MOST_OPEN}+"),
            site: None,
            who: None,
            due: None,
            due_basis: None,
            submitted: Some(last),
            created_at: last,
            context: Some(serde_json::json!({ "review_count": MOST_OPEN })),
            links: Vec::new(),
        });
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
