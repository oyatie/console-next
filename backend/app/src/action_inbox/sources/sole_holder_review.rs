// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll runs approved by their only approver, until someone else who could decide them
//! records the review the approval promised.
use console_action_inbox_application::{
    ActionInboxSourcePage, ActionInboxSourceQuery, page_source_items,
};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let principal = principal.clone();
    let as_of = query.as_of;
    let items = console_platform_db::with_org_conn::<
        _,
        _,
        crate::approvals::payroll_run_review::ReviewError,
    >(pool, principal.org_id, move |tx| {
        Box::pin(async move {
            crate::approvals::payroll_run_review::items(tx, &principal, as_of)
                .await
                .map_err(Into::into)
        })
    })
    .await
    .map_err(KernelError::from)?;
    let total = items.len();
    let (items, has_more) = page_source_items(items, &query);
    Ok(ActionInboxSourcePage {
        items,
        total,
        total_is_exact: true,
        has_more,
    })
}
