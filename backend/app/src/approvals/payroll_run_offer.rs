// SPDX-License-Identifier: LicenseRef-Proprietary
//! The sole-holder offer on a payroll run's approval document: the consent, read where payroll
//! is built in, and the action the document offers on it.
use super::*;
use console_kernel_core::OrgId;
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use serde_json::json;
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

/// What a payroll run's approval document offers its only holder; without payroll, nothing.
#[cfg_attr(not(feature = "payroll"), allow(dead_code))]
pub(super) enum Offer {
    /// The consent their passkey binds.
    Consent(Value),
    /// Holders who could decide the run once their accounts are linked to their person records.
    AskToLink(Vec<Uuid>),
}

#[cfg(feature = "payroll")]
pub(super) async fn sole_holder_consent(
    tx: &mut Tx<'_>,
    p: &Principal,
    run_id: Uuid,
    version: &str,
) -> Result<Option<Offer>, KernelError> {
    super::payroll_run_sole_holder::consent(tx, p, run_id, version).await
}

#[cfg(not(feature = "payroll"))]
pub(super) async fn sole_holder_consent(
    _tx: &mut Tx<'_>,
    _p: &Principal,
    _run_id: Uuid,
    _version: &str,
) -> Result<Option<Offer>, KernelError> {
    Ok(None)
}

/// Approval only, on a passkey bound to the consent and an acknowledgement.
pub(super) fn sole_holder_offer(consent: &Value) -> Value {
    let days = consent["payload"]["review_days"].as_i64().unwrap_or(0);
    json!({
        "kind": "approve",
        "step_up_required": true,
        "sole_holder": {
            "payload_hash": consent["payload_hash"],
            "notice_count": consent["payload"]["notice_count"],
            "self_receipt": consent["payload"]["self_receipt"],
            "review_due_at": (OffsetDateTime::now_utc() + time::Duration::days(days)).date().to_string(),
        },
    })
}

/// No decision for the viewer, naming the holders to ask to link their accounts.
pub(super) async fn ask_to_link(
    tx: &mut Tx<'_>,
    org: OrgId,
    holders: &[Uuid],
) -> Result<Value, KernelError> {
    let named: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, display_name FROM person_accounts_current WHERE org_id = $1 AND id = ANY($2) ORDER BY display_name, id",
    )
    .bind(org.as_uuid())
    .bind(holders)
    .fetch_all(tx.as_mut())
    .await
    .map_err(|_| KernelError::internal("approval holders unavailable"))?;
    let link_requests: Vec<Value> = named
        .into_iter()
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect();
    Ok(json!({ "kind": "none", "link_requests": link_requests }))
}

/// The days a sole-holder decision's review and its approval may take.
pub(super) async fn review_settings(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
) -> Result<(i64, i64), KernelError> {
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await
        .map_err(|_| KernelError::internal("clock unavailable"))?;
    let keys = [
        SettingKey::ReviewSoleHolderExceptionDue,
        SettingKey::ExceptionsApprovalTtlDays,
    ];
    let settings = resolve_in_tx(tx.as_mut(), org, &keys, None, now).await?;
    let int = |key| match settings
        .get(&key)
        .and_then(|v| v.as_ref().ok())
        .map(|v| v.value)
    {
        Some(SettingValue::Int(n)) => Ok(n),
        _ => Err(KernelError::internal(
            "sole-holder review settings unavailable",
        )),
    };
    Ok((
        int(SettingKey::ReviewSoleHolderExceptionDue)?,
        int(SettingKey::ExceptionsApprovalTtlDays)?,
    ))
}
