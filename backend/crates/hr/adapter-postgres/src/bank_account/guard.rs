// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every write of a salary account (HR's entry, the employee's own entry, confirmation or report)
//! is the classic payroll-diversion target: it needs a fresh passkey bound to the person, and is
//! capped per hour both for the writer and for the person written about.
use console_platform_auth::{
    MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope, MobileStepUpActionKind, PasskeyService,
};
use console_platform_authz::{Principal, access::Level};
use console_platform_db::with_org_conn;
use console_settings_domain::SettingKey;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::digest::sha256_hex;
use crate::import::caps::settings_in_tx;
use crate::rrn::govern::{refused, required, verify_binding, within_rate};

/// The audit action every account write records; the hourly caps count it.
pub(crate) const WRITE_ACTION: &str = "employee.bank_account_record";

/// The passkey binding of a write to `employee`'s salary account: the person and what the write
/// does (`CONFIRM`, `REPORT`, or an entry's `RECORD:{bank code}:{last four}`), so a proof for one
/// act or one number proves no other. Never the number: a digest of it could be brute-forced.
#[must_use]
pub fn write_binding(employee: Uuid, operation: &str) -> MobilePasskeyStepUpBinding {
    MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::PiiRecord,
        employee,
        sha256_hex(format!("BANK_ACCOUNT:{operation}:{employee}").as_bytes()),
    )
}

pub(super) fn rate_limited() -> HrError {
    refused(
        http::StatusCode::TOO_MANY_REQUESTS,
        "bank_account_rate_limited",
        "retry after the oldest change leaves the rolling one-hour window",
    )
}

/// Whether `employee`'s account was written fewer times in the last hour than the tenant's cap.
pub(super) async fn person_within_rate(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
) -> Result<bool, HrError> {
    let org = *principal.org_id.as_uuid();
    let key = SettingKey::PrivacyRevealRatePerHour;
    let limit = settings_in_tx(tx, org, &[key])
        .await?
        .get(&key)
        .and_then(|v| v.as_int())
        .ok_or_else(|| HrError::internal("account write policy did not resolve"))?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = $2 \
           AND target_type = 'employee' AND target_id = $3 AND created_at > now() - interval '1 hour'",
    )
    .bind(org)
    .bind(WRITE_ACTION)
    .bind(employee.to_string())
    .fetch_one(tx.as_mut())
    .await?;
    Ok(count < limit)
}

/// Refuses, before the tenant's keys are resolved, a number write its transaction would refuse
/// anyway: resolving them may provision the tenant's data key, an audited write of its own. HR's
/// entry needs Bank edit over the person (`over`), the employee's own a linked employee; both need
/// a passkey. A read outside the write's transaction; the checks inside it stay the authority.
pub(crate) async fn precheck_seal(
    pool: &PgPool,
    principal: &Principal,
    over: Option<Uuid>,
    proof: bool,
) -> Result<(), HrError> {
    let caller = principal.clone();
    with_org_conn::<_, _, HrError>(pool, principal.org_id, move |tx| {
        Box::pin(async move {
            match over {
                Some(employee) => {
                    if !super::bank_level_at(tx, &caller, employee, Level::Edit).await? {
                        return Err(super::out_of_scope());
                    }
                }
                None => {
                    crate::certificates::self_service::require_self_employee(tx, &caller).await?;
                }
            }
            Ok(())
        })
    })
    .await?;
    if proof { Ok(()) } else { Err(required()) }
}

/// Refuses a write without a fresh passkey bound to it ([`write_binding`]) or over either hourly
/// cap; the caller has already checked the writer may write here.
pub(crate) async fn guard_write(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    operation: &str,
    step_up: Option<MobilePasskeyStepUpEnvelope>,
    passkeys: Option<&PasskeyService>,
) -> Result<(), HrError> {
    let (Some(proof), Some(passkeys)) = (step_up, passkeys) else {
        return Err(required());
    };
    if !within_rate(tx, principal, &[WRITE_ACTION]).await?
        || !person_within_rate(tx, principal, employee).await?
    {
        return Err(rate_limited());
    }
    verify_binding(
        tx,
        principal,
        write_binding(employee, operation),
        proof,
        passkeys,
    )
    .await
}
