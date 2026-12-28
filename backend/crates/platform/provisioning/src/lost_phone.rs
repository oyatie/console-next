// SPDX-License-Identifier: LicenseRef-Proprietary
//! A lost phone, reported from the sign-in page by somebody who proves nothing. The report is a record that
//! whoever hands out logins finds in their inbox; it never touches the account itself.

use crate::ProvisioningError;
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_platform_db::{DbError, with_audits};
use sqlx::{PgPool, Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// A report nobody acted on lapses, so a stranger's prank leaves the inbox by itself.
const OPEN_FOR: Duration = Duration::days(7);
/// What one company's inbox takes from strangers; further names are answered alike and not recorded, and the inbox
/// says that there may be more.
pub const MOST_OPEN: usize = 20;

pub struct LostPhoneReport {
    pub user_id: Uuid,
    pub display_name: String,
    pub employee_id: Option<Uuid>,
    /// Only another holder of the ops account may reset this login.
    pub ops_holder: bool,
    pub reported_at: OffsetDateTime,
}

/// The reports still waiting: of the last week, on a login that still opens something, and older than no
/// reset or end of it.
/// The caller's transaction is armed to `org`.
// shortcut: reads a week of the company's audit rows by time, a partial index on this action once an inbox feels it.
pub async fn open_lost_phone_reports_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    now: OffsetDateTime,
) -> Result<Vec<LostPhoneReport>, sqlx::Error> {
    let rows: Vec<(Uuid, String, Option<Uuid>, bool, OffsetDateTime)> = sqlx::query_as(
        "SELECT u.id, u.display_name, u.employee_id, login.is_tenant_ops, r.reported_at \
           FROM (SELECT target_id, max(occurred_at) AS reported_at FROM audit_events \
                  WHERE org_id = $1 AND action = 'auth.lost_phone.report' AND occurred_at > $2 \
                  GROUP BY target_id) r \
           JOIN person_accounts_current u ON u.org_id = $1 AND u.id = r.target_id::uuid \
           JOIN users login ON login.org_id = u.org_id AND login.id = u.id AND (login.is_active OR login.former_until > $3) \
          WHERE NOT EXISTS (SELECT 1 FROM audit_events e \
                  WHERE e.org_id = $1 AND e.action = 'auth.refresh.revoke_all' \
                    AND e.target_type = 'user' AND e.target_id = r.target_id AND e.occurred_at > r.reported_at) \
          ORDER BY r.reported_at, u.id",
    )
    .bind(org.as_uuid())
    .bind(now - OPEN_FOR)
    .bind(now)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(user_id, display_name, employee_id, ops_holder, reported_at)| LostPhoneReport {
                user_id,
                display_name,
                employee_id,
                ops_holder,
                reported_at,
            },
        )
        .collect())
}

/// Records the report for `identifier` (a normalised sign-in ID) if it names a login with a passkey. The caller
/// learns nothing about which: every other name, and a second report, is the same `Ok(())`.
pub async fn report_lost_phone(
    pool: &PgPool,
    identifier: &str,
    now: OffsetDateTime,
) -> Result<(), ProvisioningError> {
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT o.user_id, platform_resolve_credential_org(o.credential_ids[1]) \
           FROM platform_sign_in_options($1) o WHERE o.user_id IS NOT NULL",
    )
    .bind(identifier)
    // rls-arming: ok both are narrow SECURITY DEFINER pre-auth resolvers
    .fetch_optional(pool)
    .await?;
    let Some((user_id, org)) = found else {
        return Ok(());
    };
    let org = OrgId::from_uuid(org);
    with_audits::<_, (), ProvisioningError>(pool, org, move |tx| {
        Box::pin(async move {
            let open = open_lost_phone_reports_tx(tx, org, now)
                .await
                .map_err(DbError::Sqlx)?;
            if open.len() >= MOST_OPEN || open.iter().any(|r| r.user_id == user_id) {
                return Ok(((), vec![]));
            }
            let event = AuditEvent::new(
                None,
                AuditAction::new("auth.lost_phone.report")?,
                "user",
                user_id.to_string(),
                TraceContext::generate(),
                now,
            )
            .with_org(org)
            // The person reads in their own access history that somebody reported this.
            .with_snapshots(
                None,
                Some(serde_json::json!({ "user_id": user_id, "user_subject_ids": [user_id] })),
            );
            Ok(((), vec![event]))
        })
    })
    .await
}
