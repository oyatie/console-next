// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{AuditEvent, KernelError, OrgId, Timestamp, TraceContext, UserId};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::exit::{db, sweep_credentials_tx};

/// The time for the leaver's own papers is over: the passkeys go too.
///
/// # Errors
/// A query failure; the caller rolls back.
pub async fn end_former_login(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    account: Uuid,
    now: Timestamp,
) -> Result<Vec<AuditEvent>, KernelError> {
    let ended = sqlx::query(
        "UPDATE users SET former_until = NULL
          WHERE org_id = $1 AND id = $2 AND NOT is_active AND former_until <= $3",
    )
    .bind(org.as_uuid())
    .bind(account)
    .bind(now)
    .execute(tx.as_mut())
    .await
    .map_err(db)?
    .rows_affected();
    if ended == 0 {
        return Ok(Vec::new());
    }
    let (user, trace) = (UserId::from_uuid(account), TraceContext::generate());
    let sweep = sweep_credentials_tx(tx, org, None, user, &trace, now, "former_login_over").await?;
    Ok(vec![sweep.credential_event, sweep.session_event])
}
