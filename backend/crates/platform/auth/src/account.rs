//! Transaction-scoped Account mutex shared by authentication and lifecycle owners.
use console_kernel_core::{AuditAction, AuditEvent, KernelError, OrgId, TraceContext, UserId};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::AuthError;

/// The caller arms the Company context. This does not grant authority.
/// NO KEY UPDATE permits child/audit FK checks while serializing Account owners.
pub async fn lock_account_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT is_active FROM users WHERE id = $1 AND org_id = $2 FOR NO KEY UPDATE",
    )
    .bind(user)
    .bind(*org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await
}

/// What the login of an account opens now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    Open,
    /// Somebody who has left, until this instant: their own pay slips and certificates, nothing else.
    Former(OffsetDateTime),
    Closed,
}

/// [`lock_account_tx`] for signing in, renewing a session and the request boundary, the only places that know people
/// who have left. Everything else asks `lock_account_tx`, which refuses them.
pub async fn lock_login_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
) -> Result<Option<Login>, sqlx::Error> {
    let row: Option<(bool, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT is_active, CASE WHEN former_until > clock_timestamp() THEN former_until END \
           FROM users WHERE id = $1 AND org_id = $2 FOR NO KEY UPDATE",
    )
    .bind(user)
    .bind(*org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(row.map(|row| match row {
        (true, _) => Login::Open,
        (false, Some(until)) => Login::Former(until),
        (false, None) => Login::Closed,
    }))
}

/// Whether the login opens anything at all, behind [`lock_login_tx`].
pub(crate) async fn lock_usable_login_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
) -> Result<bool, sqlx::Error> {
    let login = lock_login_tx(tx, org, user).await?;
    Ok(login.is_some_and(|login| login != Login::Closed))
}

/// Sample after the last lock wait. The argument is a trusted internal instant,
/// never a request-selected timestamp; a past value cannot extend validation.
pub async fn authentication_time_tx(
    tx: &mut Transaction<'_, Postgres>,
    trusted: OffsetDateTime,
) -> Result<OffsetDateTime, sqlx::Error> {
    let current: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(tx.as_mut())
        .await?;
    Ok(trusted.max(current))
}

/// Both HTTP aliases share the count, ownership check, deletion and audit.
/// The caller commits the returned audit in this same transaction.
pub async fn delete_self_passkey_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
    key: Uuid,
    now: OffsetDateTime,
) -> Result<AuditEvent, AuthError> {
    if lock_account_tx(tx, org, user).await? != Some(true) {
        return Err(AuthError::InvalidStoredData(
            "inactive or missing Account".into(),
        ));
    }
    let credential: Option<String> = sqlx::query_scalar(
        "SELECT credential_id FROM auth_webauthn_credentials WHERE id = $1 AND user_id = $2 AND org_id = $3 FOR UPDATE")
        .bind(key).bind(user).bind(*org.as_uuid()).fetch_optional(tx.as_mut()).await?;
    let credential = credential.ok_or_else(|| KernelError::not_found("passkey not found"))?;
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_webauthn_credentials WHERE user_id = $1 AND org_id = $2",
    )
    .bind(user)
    .bind(*org.as_uuid())
    .fetch_one(tx.as_mut())
    .await?;
    if total <= 1 {
        return Err(KernelError::conflict(
            "cannot delete your last passkey; register another first",
        )
        .into());
    }
    sqlx::query(
        "DELETE FROM auth_webauthn_credentials WHERE id = $1 AND user_id = $2 AND org_id = $3",
    )
    .bind(key)
    .bind(user)
    .bind(*org.as_uuid())
    .execute(tx.as_mut())
    .await?;
    Ok(AuditEvent::new(
        Some(UserId::from_uuid(user)),
        AuditAction::new("auth.passkey.revoke")?,
        "auth_webauthn_credential",
        key.to_string(),
        TraceContext::generate(),
        authentication_time_tx(tx, now).await?,
    )
    .with_org(org)
    .with_snapshots(
        Some(serde_json::json!({"credential_id": credential, "user_id": user})),
        None,
    ))
}

/// Ends the sessions of an account but the one named in `keep`, the open code for a further phone and the computer
/// sign-ins it approved but which have not collected their session; the passkeys stay. The caller holds the Account lock and commits the audit. Its action differs from an administrator's reset,
/// which answers a reported phone: whoever holds that phone must not close the report.
pub async fn end_own_sessions_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
    keep: Option<Uuid>,
    now: OffsetDateTime,
) -> Result<AuditEvent, AuthError> {
    let now = authentication_time_tx(tx, now).await?;
    let ended = sqlx::query(
        "UPDATE auth_refresh_token_families SET revoked_at = $3, revoked_reason = 'logout_everywhere' \
          WHERE user_id = $1 AND org_id = $2 AND revoked_at IS NULL AND id IS DISTINCT FROM $4",
    )
    .bind(user)
    .bind(*org.as_uuid())
    .bind(now)
    .bind(keep)
    .execute(tx.as_mut())
    .await?
    .rows_affected();
    sqlx::query(
        "UPDATE auth_refresh_tokens SET revoked_at = $3 \
          WHERE user_id = $1 AND org_id = $2 AND revoked_at IS NULL AND family_id IS DISTINCT FROM $4",
    )
    .bind(user)
    .bind(*org.as_uuid())
    .bind(now)
    .bind(keep)
    .execute(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE auth_bootstrap_credentials SET revoked_at = $3, revoked_reason = 'logout_everywhere' \
          WHERE user_id = $1 AND org_id = $2 AND consumed_at IS NULL AND revoked_at IS NULL",
    )
    .bind(user)
    .bind(*org.as_uuid())
    .bind(now)
    .execute(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE auth_device_login_handoffs SET consumed_at = $3 \
          WHERE approved_user_id = $1 AND approved_org_id = $2 AND consumed_at IS NULL",
    )
    .bind(user)
    .bind(*org.as_uuid())
    .bind(now)
    .execute(tx.as_mut())
    .await?;
    Ok(AuditEvent::new(
        Some(UserId::from_uuid(user)),
        AuditAction::new("auth.logout.everywhere")?,
        "user",
        user.to_string(),
        TraceContext::generate(),
        now,
    )
    .with_org(org)
    .with_snapshots(
        None,
        Some(serde_json::json!({ "revoked_family_count": ended, "kept_this_session": keep.is_some() })),
    ))
}

/// What happened to how a login opens. The person is told, because it may not have been them.
#[derive(Clone, Copy)]
pub enum SignInChange {
    Reset,
    PhoneAdded,
}

/// Leaves the person a notice about their login; the words are the client's, by this key.
pub async fn tell_sign_in_change_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
    change: SignInChange,
) -> Result<(), sqlx::Error> {
    // Operators of the service have no notices.
    if org == OrgId::platform() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO notifications (org_id, recipient_user_id, category, body, link) \
         VALUES ($1, $2, 'sign_in', $3, '{\"type\":\"screen\",\"screen\":\"account\"}')",
    )
    .bind(*org.as_uuid())
    .bind(user)
    .bind(match change {
        SignInChange::Reset => "sign_in.reset.v1",
        SignInChange::PhoneAdded => "sign_in.passkey_added.v1",
    })
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
