// SPDX-License-Identifier: LicenseRef-Proprietary
//! Accounts for many employees at once: their masked state for a preview, and their numbers,
//! opened only for the payroll transfer file or a reveal. Opened numbers live in memory for the
//! one response that carries them and are never written anywhere.
use std::collections::HashMap;
use std::sync::Arc;

use console_hr_domain::import::rrn_value::RrnVault;
use console_hr_domain::personal::bank_account::{AccountNumber, SealedAccount};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::{MaskedAccount, unavailable};
use crate::HrError;

/// One employee's account with its number opened.
pub struct OpenedAccount {
    pub employee_id: Uuid,
    pub bank_code: String,
    pub bank_name: String,
    pub holder_name: String,
    pub number: AccountNumber,
}

impl std::fmt::Debug for OpenedAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OpenedAccount({})", self.employee_id)
    }
}

/// A sealed row as loaded, not yet opened.
pub struct SealedRow {
    employee_id: Uuid,
    bank_code: String,
    bank_name: String,
    holder_name: String,
    sealed: SealedAccount,
}

/// The masked accounts of `employees`, keyed by employee.
///
/// # Errors
/// Database errors.
pub async fn masked_for(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, MaskedAccount>, HrError> {
    let rows = sqlx::query(
        "SELECT employee_id, bank_code, bank_name, account_last4, holder_name, source, recorded_at, confirmed_at \
           FROM employee_bank_accounts WHERE org_id = $1 AND employee_id = ANY($2)",
    )
    .bind(org)
    .bind(employees)
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter()
        .map(|r| -> Result<(Uuid, MaskedAccount), HrError> {
            Ok((
                r.try_get("employee_id")?,
                MaskedAccount {
                    bank_code: r.try_get("bank_code")?,
                    bank_name: r.try_get("bank_name")?,
                    account_last4: r.try_get("account_last4")?,
                    holder_name: r.try_get("holder_name")?,
                    source: r.try_get("source")?,
                    recorded_at: r.try_get("recorded_at")?,
                    confirmed_at: r.try_get("confirmed_at")?,
                },
            ))
        })
        .collect()
}

/// The sealed accounts of `employees`, to open after the caller's access record commits.
///
/// # Errors
/// Database errors.
pub async fn sealed_for(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employees: &[Uuid],
) -> Result<Vec<SealedRow>, HrError> {
    let rows = sqlx::query(
        "SELECT employee_id, bank_code, bank_name, holder_name, ciphertext, nonce, dek_wrapped, dek_nonce, \
                key_version, alg_id, kek_id, msg_id, commitment_tag \
           FROM employee_bank_accounts WHERE org_id = $1 AND employee_id = ANY($2)",
    )
    .bind(org)
    .bind(employees)
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter()
        .map(|r| -> Result<SealedRow, HrError> {
            Ok(SealedRow {
                employee_id: r.try_get("employee_id")?,
                bank_code: r.try_get("bank_code")?,
                bank_name: r.try_get("bank_name")?,
                holder_name: r.try_get("holder_name")?,
                sealed: super::store::sealed_from_row(r)?,
            })
        })
        .collect()
}

/// Open `rows` with the tenant's keys. Any row that does not open fails the whole call: a
/// transfer file never silently drops a person.
///
/// # Errors
/// 503 `bank_account_vault_unavailable` without a vault, or when a row does not open.
pub async fn open_all(
    vault: Option<&Arc<dyn RrnVault>>,
    org: Uuid,
    rows: Vec<SealedRow>,
) -> Result<Vec<OpenedAccount>, HrError> {
    let vault = vault.ok_or_else(unavailable)?;
    let scoped = vault.scoped_for_org(org).await.map_err(|_| unavailable())?;
    let accounts = scoped
        .as_ref()
        .unwrap_or(vault)
        .accounts()
        .ok_or_else(unavailable)?;
    rows.into_iter()
        .map(|row| {
            let number = accounts
                .open_account(org, row.employee_id, &row.sealed)
                .map_err(|_| unavailable())?;
            Ok(OpenedAccount {
                employee_id: row.employee_id,
                bank_code: row.bank_code,
                bank_name: row.bank_name,
                holder_name: row.holder_name,
                number,
            })
        })
        .collect()
}

/// Whether the employee has a salary account on file (a presence probe, nothing loaded).
pub(crate) async fn own_on_file(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
) -> Result<bool, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employee_bank_accounts WHERE org_id = $1 AND employee_id = $2)",
    )
    .bind(org)
    .bind(employee)
    .fetch_one(tx.as_mut())
    .await?)
}

/// The employee's own number, for their self reveal: read after its access record committed, and
/// only while the account is still bound to the same employee.
pub(crate) async fn open_own(
    pool: &sqlx::PgPool,
    principal: console_platform_authz::Principal,
    employee: Uuid,
    vault: Option<&Arc<dyn RrnVault>>,
) -> Result<serde_json::Value, HrError> {
    let org = principal.org_id;
    let rows = console_platform_db::with_org_conn::<_, _, HrError>(pool, org, move |tx| {
        Box::pin(async move {
            let (_, bound) =
                crate::certificates::self_service::require_self_employee(tx, &principal).await?;
            if bound != employee {
                return Err(HrError::from_kernel(
                    console_kernel_core::KernelError::forbidden(
                        "self-service employee binding changed",
                    ),
                ));
            }
            sealed_for(tx, *org.as_uuid(), &[employee]).await
        })
    })
    .await?;
    let opened = open_all(vault, *org.as_uuid(), rows).await?;
    let number = opened.first().ok_or_else(|| {
        HrError::from_kernel(console_kernel_core::KernelError::not_found(
            "no value is recorded for this field",
        ))
    })?;
    Ok(serde_json::json!(number.number.digits()))
}
