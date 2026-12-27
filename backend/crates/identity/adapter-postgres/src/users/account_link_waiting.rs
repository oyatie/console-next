// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employee-link requests that wait for a second person: whoever manages the logins sees them and can take one back.

use crate::users::account_link::{
    account_link_notice, account_link_stale, lock_requests_tx, require_other_account_tx,
};
use crate::{PgOrgError, PgOrgStore};
use console_identity_application::user_audit_event;
use console_kernel_core::{KernelError, TraceContext, UserId};
use console_platform_db::{with_audits, with_org_conn};
use console_platform_request_context::current_org;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct WaitingAccountLink {
    pub request_id: Uuid,
    pub user_id: Uuid,
    pub user_name: String,
    pub previous_employee_id: Option<Uuid>,
    /// The record to link; none takes the link away.
    pub employee_id: Option<Uuid>,
    pub employee_name: Option<String>,
    pub requested_by: Uuid,
    pub requester_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub requested_at: OffsetDateTime,
}

/// A request whose starting point has changed can no longer be approved, so it waits for nothing.
const WAITING: &str = "SELECT r.id AS request_id, r.user_id, COALESCE(u.display_name, '') AS user_name, \
     r.previous_employee_id, r.employee_id, e.name AS employee_name, r.requested_by, \
     COALESCE(m.display_name, '') AS requester_name, r.created_at AS requested_at \
     FROM account_link_requests r \
     JOIN person_accounts_current u ON u.org_id = r.org_id AND u.id = r.user_id \
     JOIN person_accounts_current m ON m.org_id = r.org_id AND m.id = r.requested_by \
     LEFT JOIN person_employees_current e ON e.org_id = r.org_id AND e.id = r.employee_id \
     WHERE r.org_id = $1 AND r.status = 'PENDING' AND ($2::uuid IS NULL OR r.id = $2) \
       AND r.previous_employee_id IS NOT DISTINCT FROM u.employee_id \
     ORDER BY r.created_at, r.id";

impl PgOrgStore {
    /// # Errors
    /// No tenant in this request, or a query that fails.
    pub async fn waiting_account_links(
        &self,
        request: Option<Uuid>,
    ) -> Result<Vec<WaitingAccountLink>, PgOrgError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn::<_, _, PgOrgError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_as(WAITING)
                    .bind(org.as_uuid())
                    .bind(request)
                    .fetch_all(tx.as_mut())
                    .await?)
            })
        })
        .await
    }

    /// Ends the request and leaves the link as it is; written down with the name of who did it.
    ///
    /// # Errors
    /// A request that was decided meanwhile, or one about the actor's own login.
    pub async fn cancel_account_link(
        &self,
        actor: UserId,
        waiting: WaitingAccountLink,
    ) -> Result<(), PgOrgError> {
        let org = current_org().map_err(KernelError::from)?;
        let target = UserId::from_uuid(waiting.user_id);
        let now = OffsetDateTime::now_utc();
        with_audits::<_, _, PgOrgError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                lock_requests_tx(tx, org, target).await?;
                require_other_account_tx(tx, org, target, actor).await?;
                let ended = sqlx::query(
                    "UPDATE account_link_requests SET status = 'SUPERSEDED' WHERE org_id = $1 AND id = $2 AND status = 'PENDING'",
                )
                .bind(org.as_uuid())
                .bind(waiting.request_id)
                .execute(tx.as_mut())
                .await?
                .rows_affected();
                if ended == 0 {
                    return Err(account_link_stale().into());
                }
                let message = format!(
                    "{} 계정의 직원 연결 변경 요청을 취소했습니다. 현재 연결을 유지합니다",
                    waiting.user_name
                );
                let mut readers = vec![waiting.user_id, waiting.requested_by];
                readers.retain(|reader| reader != actor.as_uuid());
                for reader in readers {
                    account_link_notice(
                        tx,
                        org,
                        UserId::from_uuid(reader),
                        waiting.request_id,
                        "CANCELLED",
                        &message,
                        waiting.employee_id.or(waiting.previous_employee_id),
                    )
                    .await?;
                }
                let event = user_audit_event(
                    "account_link.cancelled",
                    Some(actor),
                    target,
                    TraceContext::generate(),
                    now,
                )?
                .with_org(org)
                .with_snapshots(Some(serde_json::json!(&waiting)), None);
                Ok(((), vec![event]))
            })
        })
        .await
    }
}
