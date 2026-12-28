// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody left one job and works on in another: whoever administers access looks at the roles from before.
use console_action_inbox_application::{ActionInboxLink, ActionInboxSourceItem};
use console_kernel_core::KernelError;
use console_platform_access::{AccessService, former_job};
use console_platform_authz::Principal;
use time::OffsetDateTime;

pub(super) async fn items(
    pool: &sqlx::PgPool,
    principal: &Principal,
    as_of: OffsetDateTime,
) -> Result<impl Iterator<Item = ActionInboxSourceItem>, KernelError> {
    let open = former_job::open(&AccessService::new(pool.clone(), None), principal)
        .await
        .map_err(|error| super::super::source_failure("former_job_roles", format!("{error:?}")))?;
    Ok(open
        .into_iter()
        .filter(move |job| job.since <= as_of)
        .map(|job| ActionInboxSourceItem {
            due_basis: None,
            context: None,
            id: format!("former_job_roles:{}", job.account),
            kind: "former_job_roles".into(),
            ref_code: String::new(),
            title: job.name,
            site: Some(job.company),
            who: None,
            due: None,
            submitted: None,
            created_at: job.since,
            links: vec![ActionInboxLink {
                kind: "account_access".into(),
                id: job.account.to_string(),
                label: None,
            }],
        }))
}
