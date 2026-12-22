// SPDX-License-Identifier: LicenseRef-Proprietary
//! The second person's confirmation of an account HR entered for an employee who has no account
//! of their own to confirm it with: another Bank edit holder, never the one who entered it, and
//! never another account of the same person.

use console_kernel_core::KernelError;
use console_platform_auth::{MobilePasskeyStepUpEnvelope, PasskeyService};
use console_platform_authz::cedar_pbac::actions::independent_people::{Refusal, refusal_in_tx};
use console_platform_authz::{Principal, access::Level};
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::guard::guard_write;
use super::{BankAccountStatus, bank_level_at, out_of_scope, store};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::{HrError, HrService};

/// The second person's confirmation, of the account they saw.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecondConfirm {
    #[serde(with = "time::serde::rfc3339")]
    pub expected_recorded_at: OffsetDateTime,
    pub step_up: Option<MobilePasskeyStepUpEnvelope>,
}

/// Whether `principal` may confirm the employee's unconfirmed account as the second person.
pub(super) async fn can_confirm(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    can_edit: bool,
) -> Result<bool, HrError> {
    let org = *principal.org_id.as_uuid();
    let entered_by: Option<Uuid> = sqlx::query_scalar(
        "SELECT recorded_by FROM employee_bank_accounts \
          WHERE org_id = $1 AND employee_id = $2 AND confirmed_at IS NULL",
    )
    .bind(org)
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(by) = entered_by.filter(|_| can_edit) else {
        return Ok(false);
    };
    Ok(
        refusal_in_tx(tx.as_mut(), Some(by), *principal.user_id.as_uuid())
            .await
            .is_none()
            && !store::linked(tx, org, employee).await?,
    )
}

fn refused(status: http::StatusCode, code: &'static str, message: &str) -> HrError {
    let error = if status == http::StatusCode::FORBIDDEN {
        KernelError::forbidden(message)
    } else {
        KernelError::conflict(message)
    };
    HrError::from_kernel(error.with_code(code))
}

impl HrService {
    /// Confirm, as the second person, the account HR entered for an employee with no account of
    /// their own.
    ///
    /// # Errors
    /// 403 `out_of_scope` without the Bank edit grant at the person's place; 401 without a fresh
    /// passkey bound to the person's account; 429 over the hourly cap; 409 `bank_account_changed`
    /// when the account on file, or none, is not the one confirmed; 409
    /// `bank_account_confirm_by_employee` when the employee has an account to confirm it with;
    /// 403 `bank_account_second_person_required` for the person who entered it, on any of their
    /// accounts; 403 `bank_account_identity_unbound` when either account is not linked to its
    /// person, so the two cannot be told apart.
    pub async fn confirm_bank_account(
        &self,
        principal: Principal,
        employee: Uuid,
        mut confirm: SecondConfirm,
        passkeys: Option<&PasskeyService>,
    ) -> Result<BankAccountStatus, HrError> {
        let org = principal.org_id;
        let passkeys = passkeys.cloned();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                if !bank_level_at(tx, &principal, employee, Level::Edit).await? {
                    return Err(out_of_scope());
                }
                let step_up = confirm.step_up.take();
                guard_write(
                    tx,
                    &principal,
                    employee,
                    "CONFIRM",
                    step_up,
                    passkeys.as_ref(),
                )
                .await?;
                let (org_uuid, actor) = (*org.as_uuid(), *principal.user_id.as_uuid());
                let expected = Some(confirm.expected_recorded_at);
                let current = store::expect_version(tx, org_uuid, employee, expected)
                    .await?
                    .ok_or_else(super::self_service::missing)?;
                if store::linked(tx, org_uuid, employee).await? {
                    return Err(refused(
                        http::StatusCode::CONFLICT,
                        "bank_account_confirm_by_employee",
                        "the employee confirms their own account",
                    ));
                }
                // The seam for payroll-journey's sole-holder exception: with no second holder,
                // that exception, not this refusal, decides once the two lines join.
                let refusal = if current.recorded_by == actor {
                    Some(Refusal::SamePerson)
                } else {
                    refusal_in_tx(tx.as_mut(), Some(current.recorded_by), actor).await
                };
                if let Some(refusal) = refusal {
                    return Err(refused(
                        http::StatusCode::FORBIDDEN,
                        refusal.code(
                            "bank_account_identity_unbound",
                            "bank_account_second_person_required",
                        ),
                        "a second person with the Bank grant, linked to their own person record, \
                         confirms an account someone else entered",
                    ));
                }
                if !current.confirmed {
                    sqlx::query(
                        "UPDATE employee_bank_accounts SET confirmed_by = $3, confirmed_at = now() \
                          WHERE org_id = $1 AND employee_id = $2",
                    )
                    .bind(org_uuid)
                    .bind(employee)
                    .bind(actor)
                    .execute(tx.as_mut())
                    .await?;
                }
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::BankAccountRecord,
                    &[employee],
                    me,
                    json!({ "operation": "second_confirm", "field": "BANK_ACCOUNT" }),
                )?;
                let status = BankAccountStatus {
                    employee_id: employee,
                    account: store::masked(tx, org_uuid, employee).await?,
                    can_edit: true,
                    can_confirm: false,
                };
                Ok((status, vec![event]))
            })
        })
        .await
    }
}
