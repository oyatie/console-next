// SPDX-License-Identifier: LicenseRef-Proprietary
//! The employee's own salary account in their profile: what HR entered, shown masked. The employee
//! confirms it as it stands, corrects it (which seals the new number and confirms it at once), or
//! reports a change they did not make, which no transfer file pays until the account is entered
//! again or the employee confirms it. Each is a write: a fresh passkey, the hourly caps and an
//! access record. A correction tells the employee's accounts and the people paying their open
//! runs; a report tells the Bank edit holders over them and the approvers of their open runs.
use console_kernel_core::{AuditEvent, KernelError};
use console_platform_auth::{MobilePasskeyStepUpEnvelope, PasskeyService};
use console_platform_authz::Principal;
use console_refdata_domain::bank::Doubt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::guard::guard_write;
use super::store::{self, Writer};
use super::transfer::TenantVault;
use super::{BankAccountInput, record::seal};
use crate::HrError;
use crate::directory::access_log::{DirectoryAccess, access_event};

/// The account as its holder sees it in their profile.
#[derive(Debug, Clone, Serialize)]
pub struct SelfBankAccount {
    pub bank_code: String,
    pub bank_name: String,
    pub account_last4: String,
    pub holder_name: String,
    /// `HR`, `SELF` or `IMPORT`.
    pub source: String,
    /// The version a confirmation or replacement names as `expected_recorded_at`.
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: time::OffsetDateTime,
    /// The employee confirmed it, or entered it themselves.
    pub confirmed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doubt: Option<Doubt>,
}

/// `{"confirm": true}` keeps the account as it stands, `{"report": true}` reports a change the
/// employee did not make, and the four account fields replace it. Each carries `step_up`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelfBankAccountChange {
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub report: bool,
    #[serde(default)]
    pub bank_code: Option<String>,
    #[serde(default)]
    pub bank_name: Option<String>,
    #[serde(default)]
    pub account_number: Option<String>,
    #[serde(default)]
    pub holder_name: Option<String>,
    #[serde(default)]
    pub step_up: Option<MobilePasskeyStepUpEnvelope>,
    /// The `recorded_at` of the account the employee saw; absent or null when they saw none.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expected_recorded_at: Option<time::OffsetDateTime>,
}

impl std::fmt::Debug for SelfBankAccountChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SelfBankAccountChange(confirm: {}, report: {})",
            self.confirm, self.report
        )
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
            doubt: a.doubt,
            recorded_at: a.recorded_at,
        }))
}

enum Act {
    Confirm,
    Report,
    // Boxed: the input carries a step-up envelope slot, unused here.
    Replace(Box<BankAccountInput>),
}

fn act(change: SelfBankAccountChange) -> Result<Act, HrError> {
    let SelfBankAccountChange {
        confirm,
        report,
        bank_code,
        bank_name,
        account_number,
        holder_name,
        ..
    } = change;
    match (
        confirm,
        report,
        bank_code,
        bank_name,
        account_number,
        holder_name,
    ) {
        (true, false, None, None, None, None) => Ok(Act::Confirm),
        (false, true, None, None, None, None) => Ok(Act::Report),
        (
            false,
            false,
            Some(bank_code),
            Some(bank_name),
            Some(account_number),
            Some(holder_name),
        ) => Ok(Act::Replace(Box::new(BankAccountInput {
            bank_code,
            bank_name,
            account_number,
            holder_name,
            step_up: None,
            expected_recorded_at: None,
        }))),
        _ => Err(HrError::validation(
            "send confirm or report alone, or bank_code, bank_name, account_number and holder_name together",
        )),
    }
}

pub(super) fn missing() -> HrError {
    HrError::from_kernel(
        KernelError::validation("no salary account is recorded").with_code("bank_account_missing"),
    )
}

/// Apply the employee's own change inside the self-service write's transaction; returns its
/// access record.
pub(crate) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    vault: Option<&TenantVault>,
    own: (&Principal, Uuid, Option<&PasskeyService>),
    mut change: SelfBankAccountChange,
) -> Result<AuditEvent, HrError> {
    let (principal, employee, passkeys) = own;
    let (org, actor) = (*principal.org_id.as_uuid(), *principal.user_id.as_uuid());
    let step_up = change.step_up.take();
    let expected = change.expected_recorded_at;
    let act = act(change)?;
    let proves = match &act {
        Act::Confirm => "CONFIRM".to_owned(),
        Act::Report => "REPORT".to_owned(),
        Act::Replace(input) => input.check()?.operation(),
    };
    guard_write(tx, principal, employee, &proves, step_up, passkeys).await?;
    let on_file = store::expect_version(tx, org, employee, expected)
        .await?
        .is_some();
    let writer = Writer {
        org,
        employee,
        actor,
        source: "SELF",
    };
    let operation = match act {
        Act::Confirm | Act::Report if !on_file => return Err(missing()),
        Act::Confirm => {
            sqlx::query(
                "UPDATE employee_bank_accounts SET confirmed_by = $3, confirmed_at = now(), reported_at = NULL \
                  WHERE org_id = $1 AND employee_id = $2 AND confirmed_at IS NULL",
            )
            .bind(org)
            .bind(employee)
            .bind(actor)
            .execute(tx.as_mut())
            .await?;
            "self_confirm"
        }
        Act::Report => {
            sqlx::query(
                "UPDATE employee_bank_accounts SET confirmed_by = NULL, confirmed_at = NULL, reported_at = now() \
                  WHERE org_id = $1 AND employee_id = $2",
            )
            .bind(org)
            .bind(employee)
            .execute(tx.as_mut())
            .await?;
            super::payroll_notice::notify_report(tx, &writer).await?;
            "self_report"
        }
        Act::Replace(input) => {
            let account = input.check()?;
            let sealed = seal(vault, org, employee, &account)?;
            store::replace(tx, &writer, &account, &sealed).await?;
            store::notify_employee(tx, &writer).await?;
            super::payroll_notice::notify_open_runs(tx, &writer).await?;
            "self_replace"
        }
    };
    access_event(
        principal,
        DirectoryAccess::BankAccountRecord,
        &[employee],
        Some(employee),
        json!({ "operation": operation, "field": "BANK_ACCOUNT" }),
    )
}
