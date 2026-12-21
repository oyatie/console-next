// SPDX-License-Identifier: LicenseRef-Proprietary
//! The sole-holder offer on a payroll run's approval document: the consent, read where payroll
//! is built in, and the action the document offers on it.
use super::*;
use serde_json::json;
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

#[cfg(feature = "payroll")]
pub(super) async fn sole_holder_consent(
    tx: &mut Tx<'_>,
    p: &Principal,
    run_id: Uuid,
    version: &str,
) -> Result<Option<Value>, KernelError> {
    super::payroll_run_sole_holder::consent(tx, p, run_id, version).await
}

#[cfg(not(feature = "payroll"))]
pub(super) async fn sole_holder_consent(
    _tx: &mut Tx<'_>,
    _p: &Principal,
    _run_id: Uuid,
    _version: &str,
) -> Result<Option<Value>, KernelError> {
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
            "review_due_at": (OffsetDateTime::now_utc() + time::Duration::days(days)).date().to_string(),
        },
    })
}
