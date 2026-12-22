// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll approval step decision execution (audited transaction seam with
//! overtime checks, optimistic step/version binding, and pay-group guard).
#[cfg(feature = "payroll")]
use super::decision::changed;
#[cfg(feature = "payroll")]
use super::payroll_run_detail::map_payroll_status;
use super::*;
#[cfg(feature = "payroll")]
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
#[cfg(feature = "payroll")]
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
async fn verify_pay_group_authority_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: console_kernel_core::OrgId,
    run_id: Uuid,
    actor: Uuid,
    delegator: Option<Uuid>,
) -> Result<(), PayrollDecideTxError> {
    // Read in the transaction that writes, so a revoked grant, or a line moved out of a
    // scoped approver's workplaces since admission, refuses the decision: authority over
    // the pay group alone would approve the out-of-scope line with the rest.
    let authority_user = delegator.unwrap_or(actor);
    let decides = console_payroll_adapter_postgres::approval_steps::decides_run_in_tx(
        tx,
        *org.as_uuid(),
        run_id,
        authority_user,
    )
    .await
    .map_err(|e| PayrollDecideTxError::Kernel(e.into_kernel_error()))?;
    if decides {
        Ok(())
    } else {
        Err(PayrollDecideTxError::Kernel(super::document::missing()))
    }
}

#[cfg(feature = "payroll")]
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_decision(
    pool: &sqlx::PgPool,
    principal: &Principal,
    run_id: Uuid,
    decision_str: &'static str,
    reason_code: Option<String>,
    comment: Option<String>,
    expected_step_id: Option<Uuid>,
    expected_version: String,
    (step_up_verified, sole_holder): (bool, Option<(console_platform_auth::PasskeyService, Value)>),
) -> Result<Value, KernelError> {
    use console_payroll_adapter_postgres::approval_steps::{
        PayrollStepDecisionInput, decide_as_sole_holder_in_tx, decide_payroll_approval_step_in_tx,
    };
    use console_payroll_adapter_postgres::lifecycle::LifecycleError;

    let org = principal.org_id;
    let actor = principal.user_id;
    let action_name = if decision_str == "RETURN" {
        "payroll_run.approval.return"
    } else {
        "payroll_run.approval.decide"
    };
    let decider = principal.clone();
    let outcome =
        console_platform_db::with_audits::<_, _, PayrollDecideTxError>(pool, org, move |tx| {
            Box::pin(async move {
                let audited_reason = reason_code.clone();
                // The only holder's approval records its exception first, in this transaction.
                let exception = match sole_holder {
                    Some((passkeys, step_up)) => Some(
                        super::payroll_run_sole_holder::record_in_tx(
                            tx,
                            passkeys,
                            &decider,
                            run_id,
                            &expected_version,
                            step_up,
                        )
                        .await
                        .map_err(PayrollDecideTxError::Kernel)?,
                    ),
                    None => None,
                };
                let input = PayrollStepDecisionInput {
                    run_id,
                    actor: *actor.as_uuid(),
                    decision: decision_str,
                    reason_code: reason_code.as_deref(),
                    comment: comment.as_deref(),
                    expected_step_id,
                    expected_version: Some(expected_version.as_str()),
                    verify: Some(console_payroll_rest::OVERTIME_CHECKS),
                    step_up_verified: step_up_verified || exception.is_some(),
                };
                let decided = match exception {
                    Some(exception) => decide_as_sole_holder_in_tx(tx, input, exception).await,
                    None => decide_payroll_approval_step_in_tx(tx, input).await,
                };
                let res = decided.map_err(|e| match e {
                    LifecycleError::StaleVersion => PayrollDecideTxError::Kernel(changed()),
                    other => PayrollDecideTxError::Kernel(other.into_kernel_error()),
                })?;
                verify_pay_group_authority_in_tx(
                    tx,
                    org,
                    run_id,
                    *actor.as_uuid(),
                    res.acted_as_delegate_for,
                )
                .await?;
                let action = AuditAction::new(action_name).map_err(PayrollDecideTxError::Kernel)?;
                let event = AuditEvent::new(
                    Some(actor),
                    action,
                    "payroll_draft_run",
                    run_id.to_string(),
                    TraceContext::generate(),
                    OffsetDateTime::now_utc(),
                )
                .with_org(org)
                .with_snapshots(
                    None,
                    Some(json!({
                        "decision": res.decision,
                        "step_id": res.step_id,
                        "run_status": res.run_status,
                        "acted_as_delegate_for": res.acted_as_delegate_for,
                        "reason_code": audited_reason,
                        "sole_holder_exception_id": exception,
                    })),
                );
                Ok((res, vec![event]))
            })
        })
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
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_decision(
    _pool: &sqlx::PgPool,
    _principal: &Principal,
    _run_id: Uuid,
    _decision_str: &'static str,
    _reason_code: Option<String>,
    _comment: Option<String>,
    _expected_step_id: Option<Uuid>,
    _expected_version: String,
    _step_up: (bool, Option<(console_platform_auth::PasskeyService, Value)>),
) -> Result<Value, KernelError> {
    Err(super::document::missing())
}
