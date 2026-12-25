// SPDX-License-Identifier: LicenseRef-Proprietary
//! Access on a department that closes, or closed, for whoever manages access there to decide:
//! one row a change, due the day the department closes.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_kernel_core::KernelError;
use console_orgchange_adapter_postgres::{PgOrgChangeError, open_access_moves_in_tx};
use console_platform_authz::Principal;
use time::macros::offset;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let (org, actor, now) = (principal.org_id, principal.user_id, query.now);
    let open = console_platform_db::with_org_conn::<_, _, PgOrgChangeError>(pool, org, move |tx| {
        Box::pin(open_access_moves_in_tx(tx, org, actor, now))
    })
    .await
    .map_err(|error| super::super::source_failure("access_move", error))?;
    let items: Vec<_> = open
        .into_iter()
        .map(|change| ActionInboxSourceItem {
            due_basis: None,
            context: Some(serde_json::json!({
                "access_moves": {"count": change.count, "closed": change.closed}
            })),
            id: format!("access_move:{}", change.id),
            kind: "access_move".into(),
            ref_code: change.code,
            title: change.label,
            site: None,
            who: None,
            due: Some(change.effective_date.midnight().assume_offset(offset!(+9))),
            submitted: None,
            created_at: change.created_at,
            links: vec![ActionInboxLink {
                kind: "access_move".into(),
                id: change.id.to_string(),
                label: None,
            }],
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
