//! Incomplete statutory register facts: one row until nobody lacks any, since one screen completes them all.

use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
};
use console_hr_adapter_postgres::HrService;
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use sqlx::PgPool;

const NAMESPACE: &str = "hr_register";

pub(crate) async fn page(
    pool: &PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let group = HrService::new(pool.clone())
        .register_review_group(principal, query.as_of)
        .await
        .map_err(|error| {
            tracing::error!(source = NAMESPACE, error = %error.message, "action-inbox source read failed");
            KernelError::internal("failed to load action inbox")
        })?;
    let Some(group) = group else {
        return Ok(super::super::empty_source_page());
    };
    let (id, name, created_at, missing_fields) = group.first;
    Ok(super::one_row(
        ActionInboxSourceItem {
            due_basis: None,
            context: Some(
                serde_json::json!({ "review_count": group.total, "register": { "missing_fields": missing_fields } }),
            ),
            id: format!("{NAMESPACE}:{id}"),
            kind: "register_review".to_owned(),
            ref_code: String::new(),
            title: name,
            site: None,
            who: None,
            due: None,
            submitted: None,
            links: vec![ActionInboxLink {
                kind: "employee".to_owned(),
                id: id.to_string(),
                label: None,
            }],
            created_at,
        },
        "register",
        group.total,
        principal.org_id,
        &query,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_kernel_core::{BranchScope, OrgId, UserId};
    use time::OffsetDateTime;

    #[tokio::test]
    async fn no_directory_manage_grant_exposes_no_register_followups() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://unused:unused@127.0.0.1:1/unused")
            .expect("valid lazy pool");
        let principal = Principal::new(
            UserId::new(),
            OrgId::new(),
            Default::default(),
            BranchScope::All,
        );
        let page = page(
            &pool,
            &principal,
            ActionInboxSourceQuery {
                filter: Default::default(),
                require_exact_total: false,
                now: OffsetDateTime::now_utc(),
                as_of: OffsetDateTime::now_utc(),
                after: None,
                limit: 10,
            },
        )
        .await
        .expect("a denied source is empty");
        assert!(page.items.is_empty());
        assert_eq!(page.total, 0);
        assert!(page.total_is_exact);
        assert!(!page.has_more);
    }
}
