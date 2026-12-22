// SPDX-License-Identifier: LicenseRef-Proprietary
//! The second person's confirmation of an account HR entered for an employee who has no account
//! of their own to confirm it with: another Bank edit holder, never the one who entered it, and
//! never another account of the same person. When nobody else holds Bank edit there, the one who
//! entered it confirms it alone on a recorded exception instead ([`super::sole_holder`]).

use console_kernel_core::{AuditEvent, KernelError};
use console_platform_auth::{MobilePasskeyStepUpEnvelope, PasskeyService};
use console_platform_authz::cedar_pbac::actions::independent_people::{Refusal, refusal_in_tx};
use console_platform_authz::{Principal, access::Level};
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::guard::guard_write;
use super::sole_holder::{self, BankSoleHolderPort};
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
    /// The only holder's acknowledgement that they confirm alone, on a recorded exception.
    #[serde(default)]
    pub sole_holder_acknowledged: bool,
    /// The only holder's passkey, bound to the status's `sole_holder.payload_hash`, in place of
    /// `step_up`.
    #[serde(default)]
    pub sole_holder_step_up: Option<Value>,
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

fn by_employee() -> HrError {
    refused(
        http::StatusCode::CONFLICT,
        "bank_account_confirm_by_employee",
        "the employee confirms their own account",
    )
}

/// Why `actor` may not confirm an account `entered_by` entered, if they may not.
async fn second_person_refusal(
    tx: &mut Transaction<'_, Postgres>,
    entered_by: Uuid,
    actor: Uuid,
) -> Option<HrError> {
    let refusal = if entered_by == actor {
        Some(Refusal::SamePerson)
    } else {
        refusal_in_tx(tx.as_mut(), Some(entered_by), actor).await
    };
    refusal.map(|refusal| {
        refused(
            http::StatusCode::FORBIDDEN,
            refusal.code(
                "bank_account_identity_unbound",
                "bank_account_second_person_required",
            ),
            "a second person with the Bank grant, linked to their own person record, \
             confirms an account someone else entered",
        )
    })
}

/// The confirmation's access record and the account as it now stands.
async fn confirmed(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    operation: &str,
) -> Result<(BankAccountStatus, Vec<AuditEvent>), HrError> {
    let me = actor_employee_id(tx, principal).await?;
    let event = access_event(
        principal,
        DirectoryAccess::BankAccountRecord,
        &[employee],
        me,
        json!({ "operation": operation, "field": "BANK_ACCOUNT" }),
    )?;
    let status = BankAccountStatus {
        employee_id: employee,
        account: store::masked(tx, *principal.org_id.as_uuid(), employee).await?,
        can_edit: true,
        can_confirm: false,
    };
    Ok((status, vec![event]))
}

/// The only holder's confirmation: the same checks in the same order, with the consent's passkey
/// in place of the account-write passkey.
async fn alone(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    confirm: &SecondConfirm,
    step_up: Value,
    passkeys: Option<&PasskeyService>,
    port: Option<&dyn BankSoleHolderPort>,
) -> Result<(BankAccountStatus, Vec<AuditEvent>), HrError> {
    sole_holder::guard(tx, principal, employee, confirm.sole_holder_acknowledged).await?;
    let (org, actor) = (*principal.org_id.as_uuid(), *principal.user_id.as_uuid());
    let current = store::expect_version(tx, org, employee, Some(confirm.expected_recorded_at))
        .await?
        .ok_or_else(super::self_service::missing)?;
    if store::linked(tx, org, employee).await? {
        return Err(by_employee());
    }
    // A repeat of this holder's confirmation alone writes nothing more; any other confirmed
    // account was not theirs to confirm alone.
    let done = if current.confirmed {
        sole_holder::confirmed_alone(tx, principal, employee).await?
    } else {
        sole_holder::confirm(tx, principal, employee, step_up, passkeys, port)
            .await?
            .is_some()
    };
    if !done {
        // No longer the only holder: refused as anyone else is, and never confirmed on this
        // passkey, which binds the consent and not the account write.
        return Err(second_person_refusal(tx, current.recorded_by, actor)
            .await
            .unwrap_or_else(|| {
                refused(
                    http::StatusCode::CONFLICT,
                    "bank_account_changed",
                    "the salary account changed since it was read; reload it",
                )
            }));
    }
    confirmed(tx, principal, employee, "sole_holder_confirm").await
}

impl HrService {
    /// Confirm, as the second person, the account HR entered for an employee with no account of
    /// their own; or, as the only Bank edit holder there, confirm the account they entered alone.
    ///
    /// # Errors
    /// 403 `out_of_scope` without the Bank edit grant at the person's place; 401 without a fresh
    /// passkey bound to the person's account; 429 over the hourly cap; 409 `bank_account_changed`
    /// when the account on file, or none, is not the one confirmed; 409
    /// `bank_account_confirm_by_employee` when the employee has an account to confirm it with;
    /// 403 `bank_account_second_person_required` for the person who entered it, on any of their
    /// accounts; 403 `bank_account_identity_unbound` when either account is not linked to its
    /// person, so the two cannot be told apart. Confirming alone: 422 `acknowledge_sole_holder`
    /// without the acknowledgement; 403 `step_up_failed` for a passkey not bound to the consent;
    /// 409 `lifecycle.refuse.stale_version` when the consent changed since it was offered; the
    /// refusals above when the confirmer is no longer the only holder.
    pub async fn confirm_bank_account(
        &self,
        principal: Principal,
        employee: Uuid,
        mut confirm: SecondConfirm,
        passkeys: Option<&PasskeyService>,
    ) -> Result<BankAccountStatus, HrError> {
        let org = principal.org_id;
        let passkeys = passkeys.cloned();
        let port = self.bank_sole_holder.clone();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                if !bank_level_at(tx, &principal, employee, Level::Edit).await? {
                    return Err(out_of_scope());
                }
                if let Some(proof) = confirm.sole_holder_step_up.take() {
                    let (passkeys, port) = (passkeys.as_ref(), port.as_deref());
                    return alone(tx, &principal, employee, &confirm, proof, passkeys, port).await;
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
                    return Err(by_employee());
                }
                if let Some(refusal) = second_person_refusal(tx, current.recorded_by, actor).await {
                    return Err(refusal);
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
                confirmed(tx, &principal, employee, "second_confirm").await
            })
        })
        .await
    }
}
