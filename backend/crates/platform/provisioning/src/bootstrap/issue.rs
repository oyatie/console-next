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
/// Few, because the slip lies about for a week and opens pay slips; people know their own birth date.
const BIRTH_DATE_TRIES: i16 = 3;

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
            sqlx::query(
                "UPDATE auth_bootstrap_credentials SET birth_date_tries = $2 WHERE id = $1",
            )
            .bind(issue.credential_id)
            .bind(BIRTH_DATE_TRIES)
            .execute(tx.as_mut())
            .await?;
            issue.asks_birth_date = true;
        }
        Ok((issue, events))
    }
}

/// How long a code for this account may live, and whether it asks the birth date. A plain employee login (no role,
/// no grant) opens one person's own pages, so its code may wait a week on a printed slip and asks the birth date;
/// with none on file it lives a day. Any other account gets `otherwise`. No code outlives the person's last day.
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
          WHERE u.id = $1 AND u.org_id = $2 AND cardinality(u.roles) = 0 \
            AND NOT EXISTS (SELECT 1 FROM access_grants g \
                WHERE g.org_id = u.org_id AND g.account_id = u.id AND g.status <> 'REVOKED' \
                  AND (g.valid_to IS NULL OR g.valid_to > $3))",
    )
    .bind(user_id)
    .bind(*org.as_uuid())
    .bind(now)
    .fetch_optional(tx.as_mut())
    .await?;
    let (ttl, asks_birth_date) = match plain {
        Some(true) => (PLAIN_LOGIN_TTL, true),
        Some(false) => (ONE_DAY, false),
        None => (otherwise, false),
    };
    match work_ends_at_tx(tx, org, user_id).await? {
        Some(end) if end <= now => Err(ProvisioningError::Conflict("employment_ended".to_owned())),
        Some(end) => Ok((ttl.min(end - now), asks_birth_date)),
        None => Ok((ttl, asks_birth_date)),
    }
}

/// The midnight after the last day this login's person works here, once every job they hold in the company has an
/// exit on record. The owner's login follows the handover instead.
pub(crate) async fn work_ends_at_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user_id: Uuid,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT CASE WHEN bool_and(job.employment_status = 'EXITED') \
                     THEN max(COALESCE(entity_retirement_on(job.exit_on)::timestamp AT TIME ZONE 'Asia/Seoul', 'epoch')) END \
           FROM users u \
           JOIN employees job ON job.org_id = u.org_id AND job.merged_into_employee_id IS NULL \
                AND job.employment_status <> 'VOIDED' \
                AND (job.id = u.employee_id OR EXISTS (SELECT 1 FROM employee_person_bindings own \
                    JOIN employee_person_bindings other ON other.org_id = own.org_id AND other.person_id = own.person_id \
                    WHERE own.org_id = u.org_id AND own.employee_id = u.employee_id AND other.employee_id = job.id)) \
          WHERE u.id = $1 AND u.org_id = $2 AND NOT u.is_tenant_ops",
    )
    .bind(user_id)
    .bind(*org.as_uuid())
    .fetch_one(tx.as_mut())
    .await
}
