// SPDX-License-Identifier: LicenseRef-Proprietary
//! An employee whose salary bank account HR records as registered, or no longer registered, is
//! told, so they can confirm it or correct it from their account page. No account number is
//! stored or sent: the notice names the change, never the account.
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::write::LedgerMeta;

/// Records the change in the bank-account ledger; one HR made, and not the employee's own
/// request, is told to the employee.
pub(super) async fn record_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    (old_value, new_value): (Option<bool>, bool),
    meta: &LedgerMeta<'_>,
) -> Result<(), sqlx::Error> {
    let attestation: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_bank_account_attestations \
         (org_id, employee_id, old_value, new_value, reason_code, note, \
          attested_by, change_request_id, review_required) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(org)
    .bind(employee)
    .bind(old_value)
    .bind(new_value)
    .bind(meta.reason_code)
    .bind(meta.note)
    .bind(meta.corrected_by)
    .bind(meta.change_request_id)
    .bind(meta.review_required)
    .fetch_one(tx.as_mut())
    .await?;
    if meta.change_request_id.is_none() {
        notify_in_tx(tx, org, employee, attestation, meta.corrected_by).await?;
    }
    Ok(())
}

/// Notifies every active account linked to `employee`, except the one that made the change.
async fn notify_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    attestation: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO notifications (org_id, recipient_user_id, category, body, link, dedup_key) \
         SELECT $1, u.id, 'employee.bank_account', 'employee.bank_account.recorded.v1', \
                jsonb_build_object('type', 'screen', 'screen', 'account'), $3 \
         FROM users u WHERE u.org_id = $1 AND u.employee_id = $2 AND u.is_active AND u.id <> $4 \
         ON CONFLICT (org_id, recipient_user_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING",
    )
    .bind(org)
    .bind(employee)
    .bind(format!("employee.bank_account:{attestation}"))
    .bind(actor)
    .execute(tx.as_mut())
    .await
    .map(drop)
}
