// SPDX-License-Identifier: LicenseRef-Proprietary
//! A first sign-in code that three wrong birth dates used up, for whoever hands out logins: ask the person, then
//! make a new code on their account. The account stands in the directory, so whoever cannot read that is not asked.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_hr_adapter_postgres::authz::{Tier, hr_reach_in};
use console_kernel_core::KernelError;
use console_platform_authz::{Feature, Principal, authorize_account_management};
use console_platform_db::DbError;
use console_platform_provisioning::open_birth_date_failures_tx;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let reads_accounts =
        hr_reach_in(principal, Feature::EmployeeDirectoryRead, Tier::Branch).is_ok();
    if !reads_accounts || authorize_account_management(principal).is_err() {
        return Ok(super::super::empty_source_page());
    }
    let (reader, now) = (principal.clone(), query.now);
    let open =
        console_platform_db::with_org_conn::<_, _, DbError>(pool, reader.org_id, move |tx| {
            Box::pin(async move { Ok(open_birth_date_failures_tx(tx, &reader, now).await?) })
        })
        .await
        .map_err(|error| super::super::source_failure("login_code_failed", error))?;
    let items: Vec<_> = open
        .into_iter()
        .filter(|failure| failure.failed_at <= query.as_of)
        .map(|failure| ActionInboxSourceItem {
            id: format!("login_code_failed:{}", failure.user_id),
            kind: "login_code_failed".into(),
            ref_code: String::new(),
            title: failure.display_name,
            site: None,
            who: None,
            due: None,
            due_basis: None,
            submitted: Some(failure.failed_at),
            created_at: failure.failed_at,
            context: None,
            links: vec![ActionInboxLink {
                kind: "user".into(),
                id: failure.user_id.to_string(),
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
