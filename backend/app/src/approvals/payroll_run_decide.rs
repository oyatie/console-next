// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll approval step decision execution (audited transaction seam).
use super::payroll_run_detail::map_payroll_status;
use super::*;
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use serde_json::json;

#[cfg(feature = "payroll")]
enum PayrollDecideTxError {
    Kernel(KernelError),
    Db(console_platform_db::DbError),
}

#[cfg(feature = "payroll")]
impl From<console_platform_db::DbError> for PayrollDecideTxError {
    fn from(value: console_platform_db::DbError) -> Self {
        Self::Db(value)
    }
}

#[cfg(feature = "payroll")]
pub(super) async fn execute_decision(
    pool: &sqlx::PgPool,
    principal: &Principal,
    run_id: Uuid,
    decision_str: &'static str,
    reason_code: Option<String>,
    comment: Option<String>,
) -> Result<Value, KernelError> {
    let org = principal.org_id;
    let actor = principal.user_id;
    let action_name = if decision_str == "RETURN" {
        "payroll_run.approval.return"
    } else {
        "payroll_run.approval.decide"
    };
    let outcome = console_platform_db::with_audits::<_, _, PayrollDecideTxError>(
        pool,
        org,
        move |tx| {
            Box::pin(async move {
                let res = console_payroll_adapter_postgres::approval_steps::decide_payroll_approval_step_in_tx(
                    tx,
                    run_id,
                    *actor.as_uuid(),
                    decision_str,
                    reason_code.as_deref(),
                    comment.as_deref(),
                    None,
                )
                .await
                .map_err(|e| PayrollDecideTxError::Kernel(e.into_kernel_error()))?;
                let action =
                    AuditAction::new(action_name).map_err(PayrollDecideTxError::Kernel)?;
                let event = AuditEvent::new(
                    Some(actor),
                    action,
                    "payroll_draft_run",
                    run_id.to_string(),
                    TraceContext::generate(),
                    OffsetDateTime::now_utc(),
                )
                .with_org(org);
                Ok((res, vec![event]))
            })
        },
    )
    .await
    .map_err(|e| match e {
        PayrollDecideTxError::Kernel(k) => k,
        PayrollDecideTxError::Db(d) => db(d),
    })?;
    let status = map_payroll_status(&outcome.run_status, Some(&outcome.decision));
    Ok(json!({
        "decision": outcome.decision,
        "status": status,
    }))
}

#[cfg(not(feature = "payroll"))]
pub(super) async fn execute_decision(
    _pool: &sqlx::PgPool,
    _principal: &Principal,
    _run_id: Uuid,
    _decision_str: &'static str,
    _reason_code: Option<String>,
    _comment: Option<String>,
) -> Result<Value, KernelError> {
    Err(super::document::missing())
}
