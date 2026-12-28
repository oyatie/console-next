// SPDX-License-Identifier: LicenseRef-Proprietary
//! Loosenings of a setting that somebody else planned, for those who may take them back: one row
//! a change, due when it starts.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use console_settings_adapter_postgres::{PgSettingsError, planned_loosenings_in_tx};
use console_settings_rest::authz::{authorize_somewhere, can_change};

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    if authorize_somewhere(principal).is_err() {
        return Ok(ActionInboxSourcePage {
            items: Vec::new(),
            total: 0,
            total_is_exact: true,
            has_more: false,
        });
    }
    let (org, reader) = (principal.org_id, *principal.user_id.as_uuid());
    let planned =
        console_platform_db::with_org_conn::<_, _, PgSettingsError>(pool, org, move |tx| {
            Box::pin(async move {
                planned_loosenings_in_tx(tx.as_mut(), org, reader)
                    .await
                    .map_err(PgSettingsError::from)
            })
        })
        .await
        .map_err(|error| super::super::source_failure("setting_planned", format!("{error:?}")))?;
    let items: Vec<_> = planned
        .into_iter()
        .filter(|change| can_change(principal, &change.resource_entities))
        .map(|change| ActionInboxSourceItem {
            due_basis: None,
            context: None,
            id: format!("setting_planned:{}", change.id),
            kind: "setting_planned".into(),
            ref_code: String::new(),
            title: change.set_by_name,
            site: None,
            who: None,
            due: Some(change.effective_from),
            submitted: None,
            created_at: change.created_at,
            links: vec![ActionInboxLink {
                kind: "setting".into(),
                id: change.scope_entity_id.map_or_else(
                    || change.key.as_str().to_owned(),
                    |scope| format!("{}/{scope}", change.key.as_str()),
                ),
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
