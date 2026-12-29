// SPDX-License-Identifier: LicenseRef-Proprietary
//! Decisions taken alone on a sole-holder exception (a payroll run's approval, a salary
//! account's confirmation), until someone else who could have decided records the review.
use console_action_inbox_application::{
    ActionInboxSourcePage, ActionInboxSourceQuery, page_source_items,
};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
    leave_released: bool,
) -> Result<ActionInboxSourcePage, KernelError> {
    let principal = principal.clone();
    let as_of = query.as_of;
    let items = console_platform_db::with_org_conn::<
        _,
        _,
        crate::approvals::sole_holder_review::ReviewError,
    >(pool, principal.org_id, move |tx| {
        Box::pin(async move {
            crate::approvals::sole_holder_review::items(tx, &principal, as_of, leave_released)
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
