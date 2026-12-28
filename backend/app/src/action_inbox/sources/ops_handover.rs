// SPDX-License-Identifier: LicenseRef-Proprietary
//! The last holder of the ops account leaves: a task for them and for whoever administers access here, from the day the
//! exit is confirmed until another holder is named.
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use console_platform_authz::access::{leaving_last_holder_tx, work_day};
use console_platform_db::{DbError, with_org_conn};
use serde_json::Value;
use time::OffsetDateTime;
use time::macros::offset;

fn administers_access(access: &Value) -> bool {
    access["entries"].as_array().is_some_and(|entries| {
        entries.iter().any(|entry| {
            entry["domain"] == "access"
                && entry["level"] == "edit"
                && entry["enforcement"] == "ENFORCED"
                && entry["scope"]["kind"] == "TENANT"
        })
    })
}

pub(super) async fn item(
    pool: &sqlx::PgPool,
    principal: &Principal,
    access: &Value,
    as_of: OffsetDateTime,
) -> Result<Option<ActionInboxSourceItem>, KernelError> {
    if access["is_ops"] != true && !administers_access(access) {
        return Ok(None);
    }
    let org = *principal.org_id.as_uuid();
    let found = with_org_conn::<_, _, Failed>(pool, principal.org_id, move |tx| {
        Box::pin(async move {
            let Some(leaving) = leaving_last_holder_tx(tx, org, work_day(as_of)).await? else {
                return Ok(None);
            };
            let confirmed: Option<OffsetDateTime> = sqlx::query_scalar(
                "SELECT max(c.hr_confirmed_at) FROM employee_exit_cases c JOIN users u ON u.org_id = c.org_id \
                   AND u.employee_id = c.employee_id WHERE c.org_id = $1 AND u.id = $2",
            )
            .bind(org)
            .bind(leaving.account)
            .fetch_one(tx.as_mut())
            .await
            .map_err(DbError::from)?;
            Ok(Some((leaving, confirmed)))
        })
    })
    .await
    .map_err(|Failed(error)| super::super::source_failure("ops_handover", error))?;
    Ok(found.map(|(leaving, confirmed)| ActionInboxSourceItem {
        due_basis: None,
        context: None,
        id: format!("ops_handover:{}", leaving.account),
        kind: "ops_handover".into(),
        ref_code: String::new(),
        title: leaving.name,
        site: None,
        who: None,
        due: leaving
            .last_day
            .map(|day| day.midnight().assume_offset(offset!(+9))),
        submitted: None,
        created_at: confirmed.unwrap_or(as_of).min(as_of),
        links: vec![ActionInboxLink {
            kind: "ops_holders".into(),
            id: leaving.account.to_string(),
            label: None,
        }],
    }))
}

struct Failed(String);

impl From<DbError> for Failed {
    fn from(error: DbError) -> Self {
        Self(error.to_string())
    }
}

impl From<KernelError> for Failed {
    fn from(error: KernelError) -> Self {
        Self(error.message)
    }
}
