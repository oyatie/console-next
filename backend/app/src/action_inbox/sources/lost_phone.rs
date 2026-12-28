// SPDX-License-Identifier: LicenseRef-Proprietary
//! A phone reported lost from the sign-in page, for whoever may reset that login after checking with the person.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_kernel_core::KernelError;
use console_platform_authz::{
    Principal, account_scope, authorize_account_management, manages_account_tx,
};
use console_platform_db::DbError;
use console_platform_provisioning::open_lost_phone_reports_tx;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    if authorize_account_management(principal).is_err() {
        return Ok(super::super::empty_source_page());
    }
    let (org, caller, now) = (principal.org_id, *principal.user_id.as_uuid(), query.now);
    let scope = account_scope(principal);
    let open = console_platform_db::with_org_conn::<_, _, DbError>(pool, org, move |tx| {
        Box::pin(async move {
            let mut open = Vec::new();
            for report in open_lost_phone_reports_tx(tx, org, now).await? {
                if manages_account_tx(tx, org, &scope, report.user_id)
                    .await
                    .map_err(|e| DbError::Sqlx(sqlx::Error::Protocol(e.message)))?
                {
                    open.push(report);
                }
            }
            Ok(open)
        })
    })
    .await
    .map_err(|error| super::super::source_failure("lost_phone", error))?;
    let items: Vec<_> = open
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
    let total = items.len();
    let (items, has_more) = page_source_items(items, &query);
    Ok(ActionInboxSourcePage {
        items,
        total,
        total_is_exact: true,
        has_more,
    })
}
