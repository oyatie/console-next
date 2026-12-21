// SPDX-License-Identifier: LicenseRef-Proprietary
//! The employee's own salary account in their profile: what HR entered, shown masked; the employee
//! confirms it as it stands or corrects it, which seals the new number and confirms it at once.
use std::sync::Arc;

use console_hr_domain::import::rrn_value::RrnVault;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::store::{self, Writer};
use super::{BankAccountInput, record::seal};
use crate::HrError;

/// The account as its holder sees it in their profile.
#[derive(Debug, Clone, Serialize)]
pub struct SelfBankAccount {
    pub bank_code: String,
    pub bank_name: String,
    pub account_last4: String,
    pub holder_name: String,
    /// `HR`, `SELF` or `IMPORT`.
    pub source: String,
    /// The employee confirmed it, or entered it themselves.
    pub confirmed: bool,
}

/// `{"confirm": true}` keeps the account as it stands; the four account fields replace it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelfBankAccountChange {
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub bank_code: Option<String>,
    #[serde(default)]
    pub bank_name: Option<String>,
    #[serde(default)]
    pub account_number: Option<String>,
    #[serde(default)]
    pub holder_name: Option<String>,
}

impl std::fmt::Debug for SelfBankAccountChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SelfBankAccountChange(confirm: {})", self.confirm)
    }
}

pub(crate) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
) -> Result<Option<SelfBankAccount>, HrError> {
    Ok(store::masked(tx, org, employee)
        .await?
        .map(|a| SelfBankAccount {
            bank_code: a.bank_code,
            bank_name: a.bank_name,
            account_last4: a.account_last4,
            holder_name: a.holder_name,
            source: a.source,
            confirmed: a.confirmed_at.is_some(),
        }))
}

/// Apply the employee's own change inside the self-service write's transaction.
pub(crate) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    vault: Option<&Arc<dyn RrnVault>>,
    writer: (Uuid, Uuid, Uuid),
    change: SelfBankAccountChange,
) -> Result<(), HrError> {
    let (org, employee, actor) = writer;
    let SelfBankAccountChange {
        confirm,
        bank_code,
        bank_name,
        account_number,
        holder_name,
    } = change;
    let input = match (bank_code, bank_name, account_number, holder_name) {
        (None, None, None, None) if confirm => None,
        (Some(bank_code), Some(bank_name), Some(account_number), Some(holder_name)) if !confirm => {
            Some(BankAccountInput {
                bank_code,
                bank_name,
                account_number,
                holder_name,
            })
        }
        _ => {
            return Err(HrError::validation(
                "send confirm alone, or bank_code, bank_name, account_number and holder_name together",
            ));
        }
    };
    let Some(input) = input else {
        let confirmed = sqlx::query(
            "UPDATE employee_bank_accounts SET confirmed_by = $3, confirmed_at = now() \
              WHERE org_id = $1 AND employee_id = $2 AND confirmed_at IS NULL",
        )
        .bind(org)
        .bind(employee)
        .bind(actor)
        .execute(tx.as_mut())
        .await?
        .rows_affected();
        if confirmed == 0 && store::masked(tx, org, employee).await?.is_none() {
            return Err(HrError::from_kernel(
                console_kernel_core::KernelError::validation(
                    "no salary account is recorded to confirm",
                )
                .with_code("bank_account_missing"),
            ));
        }
        return Ok(());
    };
    let account = input.check()?;
    let sealed = seal(vault, org, employee, &account).await?;
    let writer = Writer {
        org,
        employee,
        actor,
        source: "SELF",
    };
    store::replace(tx, &writer, &account, &sealed).await?;
    Ok(())
}
