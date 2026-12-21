// SPDX-License-Identifier: LicenseRef-Proprietary
//! HR enters or replaces an employee's salary account: the Bank edit grant at the person's place,
//! the number sealed before it reaches the database, the write, its access record and the notice
//! to the employee in one transaction.
use std::sync::Arc;

use console_hr_domain::import::rrn_value::RrnVault;
use console_hr_domain::personal::bank_account::SealedAccount;
use console_platform_auth::PasskeyService;
use console_platform_authz::{Principal, access::Level};
use console_platform_db::with_audits;
use serde_json::json;
use uuid::Uuid;

use super::guard::guard_write;
use super::second;
use super::store::{self, Writer};
use super::{
    BankAccountInput, BankAccountStatus, CheckedAccount, bank_level_at, out_of_scope, unavailable,
};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::{HrError, HrService};

/// Seal `account` for `employee` with the tenant's keys.
pub(super) async fn seal(
    vault: Option<&Arc<dyn RrnVault>>,
    org: Uuid,
    employee: Uuid,
    account: &CheckedAccount,
) -> Result<SealedAccount, HrError> {
    let vault = vault.ok_or_else(unavailable)?;
    let scoped = vault.scoped_for_org(org).await.map_err(|_| unavailable())?;
    scoped
        .as_ref()
        .unwrap_or(vault)
        .accounts()
        .ok_or_else(unavailable)?
        .seal_account(org, employee, &account.number)
        .map_err(|_| unavailable())
}

impl HrService {
    /// Record or replace `employee`'s salary account as HR. It stands unconfirmed until the
    /// employee confirms it; the employee is notified, and so are the approvers and Bank holders
    /// of any run not yet paid that the employee is on.
    ///
    /// # Errors
    /// 403 `out_of_scope` without the Bank edit grant at the person's place; 401 `step_up_required`
    /// or `passkey_step_up_failed` without a fresh passkey bound to the person; 429
    /// `bank_account_rate_limited` over the writer's or the person's hourly cap; 422 with the field
    /// for a malformed bank code, bank name, number or holder; 503 without a vault.
    pub async fn record_bank_account(
        &self,
        principal: Principal,
        employee: Uuid,
        mut input: BankAccountInput,
        passkeys: Option<&PasskeyService>,
    ) -> Result<BankAccountStatus, HrError> {
        let org = principal.org_id;
        let vault = self.rrn_vault.clone();
        let passkeys = passkeys.cloned();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                if !bank_level_at(tx, &principal, employee, Level::Edit).await? {
                    return Err(out_of_scope());
                }
                let step_up = input.step_up.take();
                guard_write(tx, &principal, employee, step_up, passkeys.as_ref()).await?;
                let org_uuid = *org.as_uuid();
                store::expect_version(tx, org_uuid, employee, input.expected_recorded_at).await?;
                let account = input.check()?;
                let sealed = seal(vault.as_ref(), org_uuid, employee, &account).await?;
                let writer = Writer {
                    org: org_uuid,
                    employee,
                    actor: *principal.user_id.as_uuid(),
                    source: "HR",
                };
                let replaced = store::replace(tx, &writer, &account, &sealed).await?;
                store::notify_employee(tx, &writer).await?;
                super::payroll_notice::notify_open_runs(tx, &writer).await?;
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::BankAccountRecord,
                    &[employee],
                    me,
                    json!({ "operation": if replaced { "replace" } else { "record" }, "field": "BANK_ACCOUNT" }),
                )?;
                let status = BankAccountStatus {
                    employee_id: employee,
                    account: store::masked(tx, org_uuid, employee).await?,
                    can_edit: true,
                    can_confirm: second::can_confirm(tx, &principal, employee, true).await?,
                };
                Ok((status, vec![event]))
            })
        })
        .await
    }
}
