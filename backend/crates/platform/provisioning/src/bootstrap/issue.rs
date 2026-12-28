use crate::{
    BootstrapCredentialIssue, BootstrapCredentialStore, IssueMode, ProvisioningError,
    issue_bootstrap_if_needed_tx,
};
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext, UserId};
use console_platform_db::with_audits;
use sqlx::{PgPool, Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub(crate) const ONE_DAY: Duration = Duration::days(1);
/// Days off and a holiday weekend pass before a shift worker reads the slip.
const PLAIN_LOGIN_TTL: Duration = Duration::days(7);

impl BootstrapCredentialStore {
    /// `actor` is the issuing admin, recorded on the `auth.bootstrap.issue`
    /// audit row; `None` only for system-initiated issuance.
    pub async fn issue_for_zero_credential_user(
        &self,
        pool: &PgPool,
        actor: Option<UserId>,
        user_id: Uuid,
        org: OrgId,
        now: OffsetDateTime,
        ttl: Duration,
    ) -> Result<BootstrapCredentialIssue, ProvisioningError> {
        let store = self.clone();
        with_audits::<_, BootstrapCredentialIssue, ProvisioningError>(pool, org, move |tx| {
            Box::pin(async move {
                store
                    .issue_for_zero_credential_user_tx(tx, actor, user_id, org, now, ttl)
                    .await
            })
        })
        .await
    }

    /// The same issue on the caller's transaction; the caller persists returned audits.
    pub async fn issue_for_zero_credential_user_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: Option<UserId>,
        user_id: Uuid,
        org: OrgId,
        now: OffsetDateTime,
        ttl: Duration,
    ) -> Result<(BootstrapCredentialIssue, Vec<AuditEvent>), ProvisioningError> {
        let hmac_key = self.resolve_hmac_key()?;
        // Admin-issued OTP path: the request's tenant `org` is threaded in
        // from the authenticated admin's verified token. The caller arms
        // `app.current_org`, so FORCE-RLS stamps and accepts the real org.
        let issue =
            issue_bootstrap_if_needed_tx(tx, &hmac_key, user_id, org, now, ttl, IssueMode::Reissue)
                .await?
                .ok_or(ProvisioningError::ActiveBootstrapCredentialExists)?;
        let event = AuditEvent::new(
            actor,
            AuditAction::new("auth.bootstrap.issue")?,
            "auth_bootstrap_credential",
            user_id.to_string(),
            TraceContext::generate(),
            issue.expires_at - ttl,
        )
        .with_org(org)
        .with_snapshots(
            None,
            Some(serde_json::json!({
                "user_id": user_id,
                "credential_id": issue.credential_id,
                "expires_at": issue.expires_at,
            })),
        );
        Ok((issue, vec![event]))
    }

    /// A first sign-in code that lives as long as its account allows ([`code_rule_tx`]).
    pub async fn issue_first_sign_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: Option<UserId>,
        user_id: Uuid,
        org: OrgId,
        now: OffsetDateTime,
        otherwise: Duration,
    ) -> Result<(BootstrapCredentialIssue, Vec<AuditEvent>), ProvisioningError> {
        // The issue below takes the same lock: no role can arrive between the look and the code.
        crate::require_active_account_tx(tx, org, user_id).await?;
        let (ttl, asks_birth_date) = code_rule_tx(tx, user_id, org, now, otherwise).await?;
        let (mut issue, events) = self
            .issue_for_zero_credential_user_tx(tx, actor, user_id, org, now, ttl)
            .await?;
        if asks_birth_date {
            ask_birth_date_tx(tx, &mut issue).await?;
        }
        Ok((issue, events))
    }
}

/// How long a code for this account may live, and whether it asks the birth date. A plain employee login (no role,
/// no grant, not the ops account) opens one person's own pages, so its code may wait a week on a printed slip and
/// asks the birth date; with none on file it lives a day. Any other account gets `otherwise`.
pub(crate) async fn code_rule_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    org: OrgId,
    now: OffsetDateTime,
    otherwise: Duration,
) -> Result<(Duration, bool), ProvisioningError> {
    let plain: Option<bool> = sqlx::query_scalar(
        "SELECT e.birth_date IS NOT NULL FROM users u \
           JOIN person_employees_current e ON e.id = u.employee_id AND e.org_id = u.org_id \
          WHERE u.id = $1 AND u.org_id = $2 AND cardinality(u.roles) = 0 AND NOT u.is_tenant_ops \
            AND NOT EXISTS (SELECT 1 FROM access_grants g \
                WHERE g.org_id = u.org_id AND g.account_id = u.id AND g.status <> 'REVOKED' \
                  AND (g.valid_to IS NULL OR g.valid_to > $3))",
    )
    .bind(user_id)
    .bind(*org.as_uuid())
    .bind(now)
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(match plain {
        Some(true) => (PLAIN_LOGIN_TTL, true),
        Some(false) => (ONE_DAY, false),
        None => (otherwise, false),
    })
}

pub(crate) async fn ask_birth_date_tx(
    tx: &mut Transaction<'_, Postgres>,
    issue: &mut BootstrapCredentialIssue,
) -> Result<(), ProvisioningError> {
    sqlx::query("UPDATE auth_bootstrap_credentials SET birth_date_tries = 5 WHERE id = $1")
        .bind(issue.credential_id)
        .execute(tx.as_mut())
        .await?;
    issue.asks_birth_date = true;
    Ok(())
}
