// SPDX-License-Identifier: LicenseRef-Proprietary
//! The only Bank edit holder's confirmation of an account they entered for an employee with no
//! login. Nobody else could confirm it, so they confirm it alone on a governed sole-holder
//! exception: an acknowledgement and a passkey bound to the consent, a notice to whoever else can
//! read the account, and a review once a second holder exists. The consent names the account by
//! its version, bank and last four digits, never by its number.

use std::future::Future;
use std::pin::Pin;

use console_kernel_core::{KernelError, OrgId, UserId};
use console_platform_auth::PasskeyService;
use console_platform_authz::cedar_pbac::actions::independent_people::{Refusal, refusal_in_tx};
use console_platform_authz::{Principal, access::Level};
use console_settings_domain::{SettingKey, SettingValue};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::access::{bank_candidates, bank_level_for};
use super::guard::{WRITE_ACTION, person_within_rate, rate_limited};
use super::store;
use crate::HrError;
use crate::digest::sha256_hex;
use crate::import::caps::settings_in_tx;
use crate::rrn::govern::{refused, required, within_rate};

/// The future a [`BankSoleHolderPort`] call returns; it borrows the caller's transaction.
pub type SoleHolderFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, KernelError>> + Send + 'a>>;

/// The composition root's half of a sole holder's confirmation. It owns the passkey check, the
/// governed exception and its notices, which this adapter may not reach.
pub trait BankSoleHolderPort: Send + Sync {
    /// Of `readers`, one account per person other than `actor`'s; `actor` alone when none is left.
    fn recipients<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        org: OrgId,
        actor: UserId,
        readers: Vec<Uuid>,
    ) -> SoleHolderFuture<'tx, Vec<Uuid>>;

    /// Verifies the passkey bound to `consent`, records and spends its exception and sends its
    /// notices; returns the exception's id.
    fn record<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        passkeys: PasskeyService,
        actor: UserId,
        consent: Value,
        step_up: Value,
    ) -> SoleHolderFuture<'tx, Uuid>;
}

/// What the status offers the only holder: confirm alone, with an acknowledgement and a passkey
/// bound to `payload_hash`. With `self_receipt`, nobody else can read the notice yet.
#[derive(Debug, Clone, Serialize)]
pub struct SoleHolderOffer {
    pub payload_hash: String,
    pub notice_count: usize,
    pub self_receipt: bool,
    /// The day the review is due, `YYYY-MM-DD`.
    pub review_due_at: String,
}

fn fingerprint(value: &Value) -> String {
    sha256_hex(value.to_string().as_bytes())
}

/// The consent `principal` confirms `employee`'s account alone on, or `None` when they are not
/// its sole holder: they entered it, it is unconfirmed, the employee has no login, they are linked
/// to their person, nobody else holds Bank edit at the person's place, and the tenant lets a sole
/// holder decide. The caller has checked that `principal` holds Bank edit there.
pub(super) async fn consent(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    port: Option<&dyn BankSoleHolderPort>,
) -> Result<Option<Value>, HrError> {
    let (org, actor) = (*principal.org_id.as_uuid(), *principal.user_id.as_uuid());
    let account: Option<(OffsetDateTime, String, String)> = sqlx::query_as(
        "SELECT recorded_at, bank_code, account_last4 FROM employee_bank_accounts \
          WHERE org_id = $1 AND employee_id = $2 AND recorded_by = $3 AND confirmed_at IS NULL",
    )
    .bind(org)
    .bind(employee)
    .bind(actor)
    .fetch_optional(tx.as_mut())
    .await?;
    let (Some(port), Some((recorded_at, bank_code, last4))) = (port, account) else {
        return Ok(None);
    };
    // Only an actor bound to their person can be told apart from their other accounts.
    if store::linked(tx, org, employee).await?
        || refusal_in_tx(tx.as_mut(), Some(actor), actor).await != Some(Refusal::SamePerson)
    {
        return Ok(None);
    }
    let keys = [
        SettingKey::AuthzSoleHolderMode,
        SettingKey::ReviewSoleHolderExceptionDue,
        SettingKey::ExceptionsApprovalTtlDays,
    ];
    let settings = settings_in_tx(tx, org, &keys).await?;
    if !matches!(
        settings.get(&keys[0]),
        Some(SettingValue::Code("step_up_notice_review"))
    ) {
        return Ok(None);
    }
    let mut readers = Vec::new();
    for user in bank_candidates(tx, principal.org_id, actor).await? {
        // Another account of the same person is not a second holder, nor one not linked to its
        // person: only a holder who could confirm, linked and another person, ends the offer.
        let refusal = refusal_in_tx(tx.as_mut(), Some(actor), user).await;
        if refusal == Some(Refusal::SamePerson) {
            continue;
        }
        if refusal.is_none()
            && bank_level_for(tx, principal.org_id, user, employee, Level::Edit).await?
        {
            return Ok(None);
        }
        if bank_level_for(tx, principal.org_id, user, employee, Level::View).await? {
            readers.push(user);
        }
    }
    let mut recipients = port
        .recipients(tx, principal.org_id, principal.user_id, readers)
        .await
        .map_err(HrError::from_kernel)?;
    recipients.sort_unstable();
    recipients.dedup();
    // With nobody else to tell, the holder is sent their own copy, and the notice says so.
    let self_receipt = recipients.as_slice() == [actor];
    let int = |key| {
        settings
            .get(&key)
            .and_then(|v| v.as_int())
            .ok_or_else(|| HrError::internal("sole-holder review settings unavailable"))
    };
    let recorded_at = recorded_at
        .format(&Rfc3339)
        .map_err(|_| HrError::internal("account version unavailable"))?;
    let payload = json!({"org_id": org, "employee_id": employee, "actor": actor,
    "recorded_at": recorded_at, "bank_code": bank_code, "account_last4": last4,
    "review_days": int(keys[1])?, "approval_ttl_days": int(keys[2])?, "other_eligible_holders": 0,
    "notice_count": recipients.len(), "recipients_hash": fingerprint(&json!(recipients)),
    "self_receipt": self_receipt, "notice_template": if self_receipt {
        "employee_bank_account.sole_holder.self_receipt.v1"
    } else {
        "employee_bank_account.sole_holder.recorded.v1"
    }});
    Ok(Some(
        json!({"payload_hash": fingerprint(&payload), "payload": payload, "recipients": recipients}),
    ))
}

/// The offer the status carries for the consent, if any.
pub(super) async fn offer(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    port: Option<&dyn BankSoleHolderPort>,
) -> Result<Option<SoleHolderOffer>, HrError> {
    let Some(consent) = consent(tx, principal, employee, port).await? else {
        return Ok(None);
    };
    let payload = &consent["payload"];
    let days = payload["review_days"].as_i64().unwrap_or(0);
    Ok(Some(SoleHolderOffer {
        payload_hash: consent["payload_hash"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        notice_count: payload["notice_count"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0),
        self_receipt: payload["self_receipt"].as_bool().unwrap_or(false),
        review_due_at: (OffsetDateTime::now_utc() + time::Duration::days(days))
            .date()
            .to_string(),
    }))
}

/// Refuses a sole holder's confirmation without the acknowledgement or over either hourly cap
/// every account write shares. Its passkey is checked against the consent, once recomputed.
pub(super) async fn guard(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    acknowledged: bool,
) -> Result<(), HrError> {
    if !acknowledged {
        return Err(refused(
            http::StatusCode::UNPROCESSABLE_ENTITY,
            "acknowledge_sole_holder",
            "confirming alone records an exception; acknowledge it first",
        ));
    }
    if !within_rate(tx, principal, &[WRITE_ACTION]).await?
        || !person_within_rate(tx, principal, employee).await?
    {
        return Err(rate_limited());
    }
    Ok(())
}

/// Whether `principal` confirmed `employee`'s current account alone.
pub(super) async fn confirmed_alone(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
) -> Result<bool, HrError> {
    let alone: Option<bool> = sqlx::query_scalar(
        "SELECT COALESCE(confirmed_by = $3 AND sole_holder_exception_id IS NOT NULL, false) \
           FROM employee_bank_accounts WHERE org_id = $1 AND employee_id = $2",
    )
    .bind(principal.org_id.as_uuid())
    .bind(employee)
    .bind(principal.user_id.as_uuid())
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(alone.unwrap_or(false))
}

/// Confirms the locked, unconfirmed account alone on the exception the consent, recomputed here,
/// records; `None`, with nothing written, when `principal` is no longer its sole holder.
pub(super) async fn confirm(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    step_up: Value,
    passkeys: Option<&PasskeyService>,
    port: Option<&dyn BankSoleHolderPort>,
) -> Result<Option<Uuid>, HrError> {
    let Some(passkeys) = passkeys else {
        return Err(required());
    };
    let Some(consent) = consent(tx, principal, employee, port).await? else {
        return Ok(None);
    };
    let Some(port) = port else {
        return Ok(None);
    };
    let exception = port
        .record(tx, passkeys.clone(), principal.user_id, consent, step_up)
        .await
        .map_err(HrError::from_kernel)?;
    sqlx::query(
        "UPDATE employee_bank_accounts \
            SET confirmed_by = $3, confirmed_at = now(), sole_holder_exception_id = $4 \
          WHERE org_id = $1 AND employee_id = $2",
    )
    .bind(principal.org_id.as_uuid())
    .bind(employee)
    .bind(principal.user_id.as_uuid())
    .bind(exception)
    .execute(tx.as_mut())
    .await?;
    Ok(Some(exception))
}
