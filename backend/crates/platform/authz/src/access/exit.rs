//! A leaver's access ends with the exit (access-model §5.3, governance-04).
//! Called inside the exit confirmation's transaction, so the exit and the end
//! of access commit together or not at all. The credential and session sweep
//! is shared with account deactivation.

use console_kernel_core::{
    AuditAction, AuditEvent, KernelError, OrgId, Timestamp, TraceContext, UserId,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::leaver::{end_holding_tx, other_holder_stays_tx, work_day};
use crate::Feature;

/// Who reads the reason somebody left for: whoever keeps the person's HR record, because the statutory
/// register states it, and whoever handles the exit. Everybody else reads the person, the last working
/// day and the stage.
pub const REASON_READERS: [Feature; 5] = [
    Feature::EmployeeDirectoryManage,
    Feature::ExitCaseReport,
    Feature::ExitCaseHrConfirm,
    Feature::ExitCaseHqConfirm,
    Feature::ExitSettlementManage,
];

/// Who also reads the words written about it: only whoever handles the exit.
pub const WORDS_READERS: [Feature; 4] = [
    Feature::ExitCaseReport,
    Feature::ExitCaseHrConfirm,
    Feature::ExitCaseHqConfirm,
    Feature::ExitSettlementManage,
];

/// Who reads the dismissal notice and the leave periods: whoever keeps the record or confirms the exit.
pub const NOTICE_READERS: [Feature; 2] =
    [Feature::EmployeeDirectoryManage, Feature::ExitCaseHrConfirm];

/// The lifecycle events that carry the reason and the words of an exit.
pub const EXIT_EVENTS: [&str; 3] = ["TERMINATE", "OFFBOARD", "EXIT_REVERSAL"];

/// What a reader reads of one person's exit beside the person, the last working day and the stage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExitPart {
    pub reason: bool,
    pub words: bool,
    pub notice: bool,
}

impl ExitPart {
    /// Nobody reads the reason or the words of their own exit, whatever rights they hold.
    #[must_use]
    pub fn decide(own: bool, holds: impl Fn(Feature) -> bool) -> Self {
        let any = |features: &[Feature]| !own && features.iter().any(|feature| holds(*feature));
        Self {
            reason: any(&REASON_READERS),
            words: any(&WORDS_READERS),
            notice: any(&NOTICE_READERS),
        }
    }
}

pub(super) fn db(err: sqlx::Error) -> KernelError {
    KernelError::internal(format!("access revocation failed: {err}"))
}

pub(super) fn user_event(
    action: &str,
    actor: Option<UserId>,
    user: UserId,
    trace: &TraceContext,
    at: Timestamp,
    org: OrgId,
) -> Result<AuditEvent, KernelError> {
    Ok(AuditEvent::new(
        actor,
        AuditAction::new(action)?,
        "user",
        user.to_string(),
        trace.clone(),
        at,
    )
    .with_org(org))
}

/// One credential and session sweep: its two audit events and the counts.
pub struct CredentialSweep {
    pub credential_event: AuditEvent,
    pub session_event: AuditEvent,
    pub revoked_credentials: u64,
    pub revoked_families: u64,
}

/// Delete every passkey of `user` and [`end_sessions_tx`]. Idempotent. `reason`
/// is recorded on both events; no `actor` is the daily run.
///
/// # Errors
/// A query failure; the caller rolls back.
pub async fn sweep_credentials_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<UserId>,
    user: UserId,
    trace: &TraceContext,
    at: Timestamp,
    reason: &str,
) -> Result<CredentialSweep, KernelError> {
    let revoked_credentials =
        sqlx::query("DELETE FROM auth_webauthn_credentials WHERE user_id = $1")
            .bind(*user.as_uuid())
            .execute(tx.as_mut())
            .await
            .map_err(db)?
            .rows_affected();
    let credential_event = user_event("auth.passkey.revoke_all", actor, user, trace, at, org)?
        .with_snapshots(
            None,
            Some(json!({ "reason": reason, "revoked_credential_count": revoked_credentials })),
        );
    let (session_event, revoked_families) =
        end_sessions_tx(tx, org, actor, user, trace, at, reason).await?;
    Ok(CredentialSweep {
        credential_event,
        session_event,
        revoked_credentials,
        revoked_families,
    })
}

/// Revoke every refresh-token family and token, and the first sign-in code nobody
/// used yet: an account opened again later must not revive a code from before.
/// The passkeys stay.
async fn end_sessions_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<UserId>,
    user: UserId,
    trace: &TraceContext,
    at: Timestamp,
    reason: &str,
) -> Result<(AuditEvent, u64), KernelError> {
    sqlx::query(
        "UPDATE auth_bootstrap_credentials SET revoked_at = $2, revoked_reason = $3
          WHERE user_id = $1 AND consumed_at IS NULL AND revoked_at IS NULL",
    )
    .bind(*user.as_uuid())
    .bind(at)
    .bind(reason)
    .execute(tx.as_mut())
    .await
    .map_err(db)?;
    let revoked_families = sqlx::query(
        "UPDATE auth_refresh_token_families SET revoked_at = $2, revoked_reason = $3
          WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(*user.as_uuid())
    .bind(at)
    .bind(reason)
    .execute(tx.as_mut())
    .await
    .map_err(db)?
    .rows_affected();
    sqlx::query(
        "UPDATE auth_refresh_tokens SET revoked_at = COALESCE(revoked_at, $2) WHERE user_id = $1",
    )
    .bind(*user.as_uuid())
    .bind(at)
    .execute(tx.as_mut())
    .await
    .map_err(db)?;
    let session_event = user_event("auth.refresh.revoke_all", actor, user, trace, at, org)?
        .with_snapshots(
            None,
            Some(json!({ "reason": reason, "revoked_family_count": revoked_families })),
        );
    Ok((session_event, revoked_families))
}

/// Any access token minted before now is stale to the next authorization.
async fn bump_session_generation(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: Uuid,
    at: Timestamp,
) -> Result<(), KernelError> {
    sqlx::query(
        "INSERT INTO subject_authz_versions (org_id, user_id, version, session_generation, updated_at)
         VALUES ($1, $2, 1, 1, $3)
         ON CONFLICT (org_id, user_id) DO UPDATE
         SET session_generation = subject_authz_versions.session_generation + 1,
             updated_at = EXCLUDED.updated_at",
    )
    .bind(org.as_uuid())
    .bind(user)
    .bind(at)
    .execute(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(())
}

/// End every grant of `account` at `ends_at`; one that would only start later ends as it begins and never counts.
/// None is revoked: that is final, and an exit can be taken back. Each is returned with both its ends for the receipt.
async fn end_grants(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    account: Uuid,
    ends_at: Timestamp,
) -> Result<Vec<Value>, KernelError> {
    sqlx::query_scalar(
        "WITH before AS (SELECT id, valid_to, GREATEST($3, valid_from + interval '1 microsecond') AS ends
              FROM access_grants WHERE org_id = $1 AND account_id = $2 AND status IN ('ACTIVE', 'PENDING') FOR UPDATE)
         UPDATE access_grants g SET valid_to = before.ends FROM before
          WHERE g.org_id = $1 AND g.id = before.id AND (g.valid_to IS NULL OR g.valid_to > before.ends)
          RETURNING jsonb_build_object('id', g.id, 'valid_to_before', before.valid_to, 'valid_to', g.valid_to)",
    )
    .bind(org.as_uuid())
    .bind(account)
    .bind(ends_at)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)
}

/// What an exit did to the leaver's accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitRevocation {
    /// An account linked to a job of the person, if any.
    pub account: Option<Uuid>,
    /// Grants whose end moved.
    pub grants_ended: usize,
    /// The account is suspended now (its end has passed).
    pub suspended: bool,
    /// Nobody can sign in as the leaver for work any more.
    pub over: bool,
    /// Until when the suspended login still opens the leaver's own pay slips and certificates.
    pub former_until: Option<Timestamp>,
}

/// End the access of the person behind `employee` at `ends_at`, also when
/// another job of theirs carries the link: every
/// active or pending grant ends by then, and
/// when `ends_at` is not in the future the account is suspended with its
/// passkeys and sessions. A holder of the tenant's ops account loses that too,
/// unless no other holder stays (lockout invariant): then only the sessions
/// end, and the account opens nothing but naming the next holder. With a
/// `papers_until` ahead the suspended login keeps its passkeys for the leaver's
/// own pay slips and certificates until then, and nothing else.
///
/// # Errors
/// A query failure; the caller rolls the exit back.
pub async fn revoke_privileged_access(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
    ends_at: Timestamp,
    papers_until: Option<Timestamp>,
    actor: Option<UserId>,
    now: Timestamp,
) -> Result<(ExitRevocation, Vec<AuditEvent>), KernelError> {
    let accounts: Vec<(Uuid, bool, bool, bool)> = sqlx::query_as(
        "SELECT id, is_tenant_ops, is_active, former_until IS NOT NULL FROM users
          WHERE org_id = $1 AND (employee_id = $2 OR employee_id IN (SELECT job FROM person_jobs($1, $2)))
          ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let mut done = ExitRevocation {
        account: None,
        grants_ended: 0,
        suspended: false,
        over: true,
        former_until: None,
    };
    let mut events = Vec::new();
    for account in accounts {
        let (one, written) = end_account_access(
            tx,
            org,
            employee,
            account,
            (ends_at, papers_until),
            actor,
            now,
        )
        .await?;
        done = ExitRevocation {
            account: one.account,
            grants_ended: done.grants_ended + one.grants_ended,
            suspended: done.suspended || one.suspended,
            over: done.over && one.over,
            former_until: done.former_until.max(one.former_until),
        };
        events.extend(written);
    }
    Ok((done, events))
}

async fn end_account_access(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
    (account, is_ops, is_active, had_papers): (Uuid, bool, bool, bool),
    (ends_at, papers_until): (Timestamp, Option<Timestamp>),
    actor: Option<UserId>,
    now: Timestamp,
) -> Result<(ExitRevocation, Vec<AuditEvent>), KernelError> {
    let last_holder = is_ops
        && is_active
        && !other_holder_stays_tx(tx, *org.as_uuid(), account, work_day(now)).await?;
    let user = UserId::from_uuid(account);
    let grants = end_grants(tx, org, account, ends_at).await?;

    let trace = TraceContext::generate();
    let mut events = Vec::new();
    let due = ends_at <= now;
    let suspended = due && is_active && !last_holder;
    // An exit confirmed again moves the end; a login somebody has blocked stays blocked.
    let closes = suspended || (due && had_papers);
    let former_until = papers_until.filter(|until| closes && *until > now);
    if due {
        if is_ops && !last_holder {
            end_holding_tx(tx, org, account, true, "EXIT", now).await?;
            events.push(
                user_event("ops_holder.release", actor, user, &trace, now, org)?.with_snapshots(
                    None,
                    Some(json!({ "released_user_id": account, "release_reason": "EXIT" })),
                ),
            );
        }
        if closes {
            sqlx::query("UPDATE users SET is_active = false, former_until = $3 WHERE org_id = $1 AND id = $2")
                .bind(org.as_uuid())
                .bind(account)
                .bind(former_until)
                .execute(tx.as_mut())
                .await
                .map_err(db)?;
        }
        if last_holder {
            sqlx::query(
                "UPDATE auth_refresh_token_families SET revoked_at = $2, revoked_reason = 'ops_holder_exit'
                  WHERE user_id = $1 AND revoked_at IS NULL",
            )
            .bind(account)
            .bind(now)
            .execute(tx.as_mut())
            .await
            .map_err(db)?;
        } else if former_until.is_some() {
            let (session_event, _) =
                end_sessions_tx(tx, org, actor, user, &trace, now, "employee_exit").await?;
            events.push(session_event);
        } else {
            let sweep =
                sweep_credentials_tx(tx, org, actor, user, &trace, now, "employee_exit").await?;
            events.push(sweep.credential_event);
            events.push(sweep.session_event);
        }
        bump_session_generation(tx, org, account, now).await?;
    }
    events.push(
        user_event("user.access.end_on_exit", actor, user, &trace, now, org)?.with_snapshots(
            Some(json!({ "is_active": is_active })),
            Some(json!({
                "employee_id": employee,
                "ends_at": ends_at,
                "grants_ended": grants.len(),
                "grants": &grants,
                "suspended": suspended,
                "former_until": former_until,
                "ops_holding_ended": due && is_ops && !last_holder,
                // A name of its own: the releases before wrote ops_handover_required for every holder, planned exits too.
                "only_hands_over": due && last_holder,
            })),
        ),
    );
    let done = ExitRevocation {
        account: Some(account),
        grants_ended: grants.len(),
        suspended,
        over: !is_active || suspended,
        former_until,
    };
    Ok((done, events))
}
