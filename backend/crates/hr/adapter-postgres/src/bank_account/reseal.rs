// SPDX-License-Identifier: LicenseRef-Proprietary
//! Key rotation for salary account numbers: rows sealed under a retired key or suite are re-sealed
//! in place under the active one, in bounded batches, with one audit row per batch that names
//! counts and key ids only.
use std::collections::BTreeSet;
use std::sync::Arc;

use console_hr_domain::import::rrn_value::RrnVault;
use console_kernel_core::{AuditAction, AuditEvent, AuditSource, OrgId, TraceContext};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{store::sealed_from_row, unavailable};
use crate::{HrError, HrService};

impl HrService {
    /// Re-seal at most `batch_size` stale account rows of `org` with `vault` (already scoped to
    /// the tenant); returns how many were updated.
    ///
    /// # Errors
    /// Database errors, or 503 when a row does not open.
    pub async fn reseal_bank_account_batch(
        &self,
        org: OrgId,
        vault: Arc<dyn RrnVault>,
        batch_size: i64,
    ) -> Result<usize, HrError> {
        let (Some(alg), Some(kek)) = (
            vault.active_alg_id().map(str::to_owned),
            vault.active_kek_id().map(str::to_owned),
        ) else {
            return Ok(0);
        };
        if vault.accounts().is_none() || batch_size <= 0 {
            return Ok(0);
        }
        let org_uuid = *org.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let accounts = vault.accounts().ok_or_else(unavailable)?;
                let rows = sqlx::query(
                    "SELECT employee_id, ciphertext, nonce, dek_wrapped, dek_nonce, key_version, alg_id, kek_id, \
                            msg_id, commitment_tag \
                       FROM employee_bank_accounts \
                      WHERE org_id = $1 AND (alg_id <> $2 OR kek_id <> $3) \
                      ORDER BY employee_id LIMIT $4 FOR UPDATE SKIP LOCKED",
                )
                .bind(org_uuid)
                .bind(&alg)
                .bind(&kek)
                .bind(batch_size)
                .fetch_all(tx.as_mut())
                .await?;
                let mut from_kek_ids = BTreeSet::new();
                for row in &rows {
                    let employee: Uuid = row.try_get("employee_id")?;
                    let sealed = sealed_from_row(row)?;
                    from_kek_ids.insert(sealed.kek_id.clone());
                    let fresh = accounts
                        .reseal_account(org_uuid, employee, &sealed)
                        .map_err(|_| unavailable())?;
                    sqlx::query(
                        "UPDATE employee_bank_accounts SET ciphertext = $3, nonce = $4, dek_wrapped = $5, \
                                dek_nonce = $6, key_version = $7, alg_id = $8, kek_id = $9, msg_id = $10, \
                                commitment_tag = $11 \
                          WHERE org_id = $1 AND employee_id = $2",
                    )
                    .bind(org_uuid)
                    .bind(employee)
                    .bind(&fresh.ciphertext)
                    .bind(&fresh.nonce)
                    .bind(&fresh.dek_wrapped)
                    .bind(&fresh.dek_nonce)
                    .bind(fresh.key_version)
                    .bind(&fresh.alg_id)
                    .bind(&fresh.kek_id)
                    .bind(&fresh.msg_id)
                    .bind(&fresh.commitment_tag)
                    .execute(tx.as_mut())
                    .await?;
                }
                if rows.is_empty() {
                    return Ok((0, Vec::new()));
                }
                let event = AuditEvent::new(
                    None,
                    AuditAction::new("employee.bank_account_envelope_reseal")
                        .map_err(HrError::from_kernel)?,
                    "organization",
                    org_uuid.to_string(),
                    TraceContext::generate(),
                    OffsetDateTime::now_utc(),
                )
                .with_source(AuditSource::Scheduler)
                .with_org(org)
                .with_snapshots(
                    None,
                    Some(json!({
                        "table": "employee_bank_accounts",
                        "updated": rows.len(),
                        "from_kek_ids": from_kek_ids,
                        "to_alg_id": alg,
                        "to_kek_id": kek,
                    })),
                );
                Ok((rows.len(), vec![event]))
            })
        })
        .await
    }
}
