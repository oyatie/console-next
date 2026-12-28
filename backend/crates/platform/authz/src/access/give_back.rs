// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit taken back gives back the access that it ended, and nothing that somebody else ended.

use console_kernel_core::{AuditEvent, KernelError, OrgId, Timestamp, TraceContext, UserId};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::exit::{bump_session_generation, sweep_credentials_tx, user_event};

fn db(err: sqlx::Error) -> KernelError {
    KernelError::internal(format!("access could not be given back: {err}"))
}

/// Read from the receipts of this exit: the first says what end a role had before, the last what end the exit gave it.
/// A role ended since by somebody, or given anew over the same time, stays as it is.
const GIVE_BACK: &str = "WITH ended AS (
    SELECT (one ->> 'id')::uuid AS id,
           (array_agg((one ->> 'valid_to_before')::timestamptz ORDER BY a.occurred_at))[1] AS before,
           (array_agg((one ->> 'valid_to')::timestamptz ORDER BY a.occurred_at DESC))[1] AS ends
      FROM audit_events a CROSS JOIN LATERAL jsonb_array_elements(a.after_snap -> 'grants') one
     WHERE a.org_id = $1 AND a.target_type = 'user' AND a.target_id = $2::text
       AND a.action = 'user.access.end_on_exit' AND a.occurred_at >= $3
     GROUP BY 1)
 UPDATE access_grants g SET valid_to = ended.before FROM ended
  WHERE g.org_id = $1 AND g.account_id = $2 AND g.id = ended.id AND g.status IN ('ACTIVE', 'PENDING')
    AND g.valid_to = ended.ends
    AND NOT EXISTS (SELECT 1 FROM access_grants anew
         WHERE anew.org_id = g.org_id AND anew.account_id = g.account_id AND anew.role_id = g.role_id AND anew.id <> g.id
           AND anew.status IN ('ACTIVE', 'PENDING') AND anew.scope_kind = g.scope_kind
           AND anew.include_descendants = g.include_descendants
           AND anew.legal_entity_id IS NOT DISTINCT FROM g.legal_entity_id
           AND anew.workplace_id IS NOT DISTINCT FROM g.workplace_id
           AND anew.org_unit_id IS NOT DISTINCT FROM g.org_unit_id
           AND tstzrange(anew.valid_from, anew.valid_to) && tstzrange(g.valid_from, ended.before))
  RETURNING g.id";

/// A login an exit closed since $3. One blocked before the exit, or again after it, was closed by somebody.
macro_rules! closed_by_exit {
    () => {
        "NOT u.is_active AND EXISTS (
    SELECT 1 FROM audit_events a WHERE a.org_id = u.org_id AND a.target_type = 'user' AND a.target_id = u.id::text
       AND a.action = 'user.access.end_on_exit' AND a.occurred_at >= $3 AND (a.after_snap ->> 'suspended')::boolean
       AND NOT EXISTS (SELECT 1 FROM audit_events later WHERE later.org_id = a.org_id AND later.target_type = 'user'
             AND later.target_id = a.target_id AND later.action = 'user.deactivate' AND later.occurred_at > a.occurred_at))"
    };
}

const OPEN_AGAIN: &str = concat!(
    "UPDATE users u SET is_active = true WHERE u.org_id = $1 AND u.id = $2 AND ",
    closed_by_exit!()
);
/// An exit still to come has a last day too: its login stays closed.
const HIRED_AGAIN: &str = concat!(
    "SELECT EXISTS (SELECT 1 FROM users u WHERE u.org_id = $1 AND u.id = $2
        AND person_last_day(u.org_id, u.employee_id) IS NULL AND ",
    closed_by_exit!(),
    ")"
);

/// The case is stamped by the database's clock and a receipt by this server's.
fn receipts_since(confirmed_at: Timestamp) -> Timestamp {
    confirmed_at - time::Duration::minutes(5)
}

/// Whether the exit confirmed at `confirmed_at` took the ops account from the person and nobody has named them again:
/// taken back, it gives back the login and the roles and not this.
///
/// # Errors
/// A query failure.
pub async fn ops_holding_ended_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    confirmed_at: Timestamp,
) -> Result<bool, KernelError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users u JOIN audit_events a ON a.org_id = u.org_id AND a.target_type = 'user'
                 AND a.target_id = u.id::text AND a.action = 'user.access.end_on_exit' AND a.occurred_at >= $3
                 AND (a.after_snap ->> 'ops_holding_ended')::boolean
          WHERE u.org_id = $1 AND NOT u.is_tenant_ops
            AND (u.employee_id = $2 OR u.employee_id IN (SELECT job FROM person_jobs($1, $2))))",
    )
    .bind(org)
    .bind(employee)
    .bind(receipts_since(confirmed_at))
    .fetch_one(tx.as_mut())
    .await
    .map_err(db)
}

/// Give back what the exit confirmed at `confirmed_at` ended for the person behind `employee`, also when another job of
/// theirs carries the login: its roles get the end they had before, and a login it closed opens again. Passkeys that the
/// exit deleted stay gone: then the person needs a new code.
/// The ops account does not come back by itself: another holder names its holders.
///
/// # Errors
/// A query failure; the caller rolls back.
pub async fn give_back_access(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
    confirmed_at: Timestamp,
    actor: UserId,
    now: Timestamp,
) -> Result<Vec<AuditEvent>, KernelError> {
    let accounts: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users
          WHERE org_id = $1 AND (employee_id = $2 OR employee_id IN (SELECT job FROM person_jobs($1, $2)))
          ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;
    let since = receipts_since(confirmed_at);
    let mut events = Vec::new();
    for account in accounts {
        events.extend(open_account(tx, org, employee, account, since, actor, now).await?);
    }
    Ok(events)
}

/// Whether the closed `account` belongs to somebody hired again: an exit closed it, nobody has blocked it, and no end
/// lies ahead.
///
/// # Errors
/// A query failure.
pub async fn hired_again_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    account: Uuid,
) -> Result<bool, KernelError> {
    sqlx::query_scalar(HIRED_AGAIN)
        .bind(org.as_uuid())
        .bind(account)
        .bind(Timestamp::UNIX_EPOCH)
        .fetch_one(tx.as_mut())
        .await
        .map_err(db)
}

/// Opens the login of somebody [`hired_again_tx`]. Nothing else of the time
/// before comes back: no role, and its passkeys and sessions end. Without an event the login stays closed.
///
/// # Errors
/// A query failure; the caller rolls back.
pub async fn reopen_for_rehire_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    account: Uuid,
    actor: Option<UserId>,
    now: Timestamp,
) -> Result<Vec<AuditEvent>, KernelError> {
    if !hired_again_tx(tx, org, account).await? {
        return Ok(Vec::new());
    }
    open_again(tx, org, account, Timestamp::UNIX_EPOCH).await?;
    bump_session_generation(tx, org, account, now).await?;
    let (user, trace) = (UserId::from_uuid(account), TraceContext::generate());
    let sweep = sweep_credentials_tx(tx, org, actor, user, &trace, now, "hired_again").await?;
    let opened = user_event("user.activate", actor, user, &trace, now, org)?.with_snapshots(
        Some(json!({ "is_active": false })),
        Some(json!({ "is_active": true, "reason": "hired_again" })),
    );
    Ok(vec![opened, sweep.credential_event, sweep.session_event])
}

async fn open_again(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    account: Uuid,
    since: Timestamp,
) -> Result<bool, KernelError> {
    let opened = sqlx::query(OPEN_AGAIN)
        .bind(org.as_uuid())
        .bind(account)
        .bind(since)
        .execute(tx.as_mut())
        .await
        .map_err(db)?;
    Ok(opened.rows_affected() > 0)
}

async fn open_account(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
    account: Uuid,
    since: Timestamp,
    actor: UserId,
    now: Timestamp,
) -> Result<Vec<AuditEvent>, KernelError> {
    let grants: Vec<Uuid> = sqlx::query_scalar(GIVE_BACK)
        .bind(org.as_uuid())
        .bind(account)
        .bind(since)
        .fetch_all(tx.as_mut())
        .await
        .map_err(db)?;
    let opened = open_again(tx, org, account, since).await?;
    let user = UserId::from_uuid(account);
    let trace = TraceContext::generate();
    let mut events = Vec::new();
    if opened {
        events.push(
            user_event("user.activate", Some(actor), user, &trace, now, org)?.with_snapshots(
                Some(json!({ "is_active": false })),
                Some(json!({ "is_active": true, "reason": "exit_taken_back" })),
            ),
        );
    }
    if !grants.is_empty() {
        events.push(
            user_event("user.access.give_back", Some(actor), user, &trace, now, org)?.with_snapshots(
                None,
                Some(json!({ "employee_id": employee, "grants": grants, "reason": "exit_taken_back" })),
            ),
        );
    }
    Ok(events)
}
