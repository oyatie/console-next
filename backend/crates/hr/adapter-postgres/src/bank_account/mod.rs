// SPDX-License-Identifier: LicenseRef-Proprietary
//! An employee's salary bank account. The number is sealed by the shell's vault before it is
//! stored and opened only for a passkey reveal or the payroll transfer file. Every other read gets
//! the bank and the last four digits. Each read and write needs the Bank grant at the person's
//! place, and leaves an access record that never holds the number.

mod access;
mod doubt;
mod guard;
mod payroll_notice;
mod record;
pub mod reseal;
mod second;
mod self_service;
mod sole_holder;
mod store;
pub mod transfer;

use console_hr_domain::personal::bank_account::{AccountNumber, bank_code, bank_name, holder_name};
use console_platform_authz::{Principal, access::Level};
use console_platform_db::with_audits;
use console_refdata_domain::bank::Doubt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

pub use access::{bank_edited_in_tx, bank_editor_in_tx};
pub(crate) use access::{bank_level_at, out_of_scope};
pub(crate) use doubt::doubtful_pairs_in_tx;
pub(crate) use guard::precheck_seal;
pub use guard::write_binding;
pub use second::SecondConfirm;
pub use self_service::{SelfBankAccount, SelfBankAccountChange};
pub(crate) use self_service::{apply as apply_own, load as load_own};
pub use sole_holder::{BankSoleHolderPort, SoleHolderFuture, SoleHolderOffer};
pub(crate) use store::sealed_from_row;
pub(crate) use transfer::{open_own, own_on_file};

use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::{HrError, HrService};

/// What may be shown of an account without a reveal.
#[derive(Debug, Clone, Serialize)]
pub struct MaskedAccount {
    pub bank_code: String,
    pub bank_name: String,
    pub account_last4: String,
    pub holder_name: String,
    /// `HR`, `SELF` (the employee) or `IMPORT`.
    pub source: String,
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub confirmed_at: Option<OffsetDateTime>,
    /// The bank's name and code do not fit together, or the code is on no list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doubt: Option<Doubt>,
}

#[derive(Debug, Serialize)]
pub struct BankAccountStatus {
    pub employee_id: Uuid,
    pub account: Option<MaskedAccount>,
    /// The reader holds the Bank edit grant at this person's place.
    pub can_edit: bool,
    /// The reader may confirm the unconfirmed account as the second person: the employee has no
    /// account of their own to confirm it with, and the reader did not enter it.
    pub can_confirm: bool,
}

/// The status as its reader sees it: with the offer to confirm alone when the reader is the
/// only Bank edit holder at the person's place and entered the unconfirmed account.
#[derive(Debug, Serialize)]
pub struct BankAccountRead {
    #[serde(flatten)]
    pub status: BankAccountStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sole_holder: Option<SoleHolderOffer>,
}

/// An account as HR or the employee enters it. `Debug` never prints the number.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BankAccountInput {
    pub bank_code: String,
    pub bank_name: String,
    pub account_number: String,
    pub holder_name: String,
    /// A fresh passkey assertion bound to this person's salary account ([`write_binding`]).
    #[serde(default)]
    pub step_up: Option<console_platform_auth::MobilePasskeyStepUpEnvelope>,
    /// The `recorded_at` of the account the writer saw; absent or null when they saw none.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expected_recorded_at: Option<OffsetDateTime>,
}

impl std::fmt::Debug for BankAccountInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BankAccountInput([redacted])")
    }
}

/// A checked account ready to seal.
pub(crate) struct CheckedAccount {
    bank_code: String,
    bank_name: String,
    number: AccountNumber,
    holder_name: String,
}

impl CheckedAccount {
    /// What an entry's passkey proves ([`write_binding`]): its bank code and the last four digits.
    pub(crate) fn operation(&self) -> String {
        format!("RECORD:{}:{}", self.bank_code, self.number.last4())
    }
}

impl BankAccountInput {
    pub(crate) fn check(&self) -> Result<CheckedAccount, HrError> {
        Ok(CheckedAccount {
            bank_code: bank_code(&self.bank_code).map_err(HrError::from_kernel)?,
            bank_name: bank_name(&self.bank_name).map_err(HrError::from_kernel)?,
            number: AccountNumber::parse(&self.account_number).map_err(HrError::from_kernel)?,
            holder_name: holder_name(&self.holder_name).map_err(HrError::from_kernel)?,
        })
    }
}

pub(crate) fn unavailable() -> HrError {
    HrError {
        errors: None,
        status: http::StatusCode::SERVICE_UNAVAILABLE,
        code: "bank_account_vault_unavailable",
        message: "salary bank account numbers cannot be sealed or opened on this server".to_owned(),
        refusals: None,
    }
}

impl HrService {
    /// The masked salary account of an employee (access log: a detail read).
    ///
    /// # Errors
    /// As [`Self::bank_account_read`].
    pub async fn bank_account_status(
        &self,
        principal: Principal,
        employee: Uuid,
    ) -> Result<BankAccountStatus, HrError> {
        Ok(self.bank_account_read(principal, employee).await?.status)
    }

    /// The masked salary account of an employee, with the offer to confirm it alone when the
    /// reader is its sole holder (access log: a detail read).
    ///
    /// # Errors
    /// 403 `out_of_scope` without the Bank view grant at the person's place, or for no such person.
    pub async fn bank_account_read(
        &self,
        principal: Principal,
        employee: Uuid,
    ) -> Result<BankAccountRead, HrError> {
        let org = principal.org_id;
        let port = self.bank_sole_holder.clone();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                if !bank_level_at(tx, &principal, employee, Level::View).await? {
                    return Err(out_of_scope());
                }
                let account = store::masked(tx, *org.as_uuid(), employee).await?;
                let can_edit = bank_level_at(tx, &principal, employee, Level::Edit).await?;
                let can_confirm = second::can_confirm(tx, &principal, employee, can_edit).await?;
                let sole_holder = if can_edit {
                    sole_holder::offer(tx, &principal, employee, port.as_deref()).await?
                } else {
                    None
                };
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::Detail,
                    &[employee],
                    me,
                    json!({ "view": "bank_account_masked" }),
                )?;
                let status = BankAccountStatus {
                    employee_id: employee,
                    account,
                    can_edit,
                    can_confirm,
                };
                Ok((
                    BankAccountRead {
                        status,
                        sole_holder,
                    },
                    vec![event],
                ))
            })
        })
        .await
    }
}
