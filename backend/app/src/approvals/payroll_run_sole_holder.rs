// SPDX-License-Identifier: LicenseRef-Proprietary
//! A payroll run's sole-holder approval in the approval document: the offer to the only
//! holder of payroll approval, the consent their passkey binds (the run, its step and
//! version, the calculated total, the labels the payslips will print), and the governed
//! exception the decision records.
use console_identity_adapter_postgres::second_person::HolderCapability;
use console_kernel_core::{KernelError, OrgId, UserId};
use console_platform_authz::{Feature, Principal};
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::payroll_run_offer::Offer;
use crate::wiring::orgchange_sole_holder::{SoleHolderKind, independent_recipients_in_tx};
use console_payroll_adapter_postgres::approval_steps::SoleHolderOffer;

pub(super) const PAYROLL_RUN: SoleHolderKind = SoleHolderKind {
    rule: console_governance_domain::exception::RuleCode::PayrollRunSoleHolder,
    subject_type: console_governance_domain::exception::SubjectType::PayrollRun,
    subject_key: "run_id",
    category: "payroll_run.sole_holder",
    object_kind: "payroll_run",
};

fn hash(value: &Value) -> String {
    hex::encode(Sha256::digest(value.to_string().as_bytes()))
}

/// The consent the sole holder approves `run_id` at `version` on, the unlinked holders to ask
/// instead, or `None` when they are not its sole holder.
pub(super) async fn consent(
    tx: &mut Transaction<'_, Postgres>,
    p: &Principal,
    run_id: Uuid,
    version: &str,
) -> Result<Option<Offer>, KernelError> {
    let (org, actor) = (p.org_id, p.user_id);
    let step = match console_payroll_adapter_postgres::approval_steps::sole_holder_step_in_tx(
        tx,
        run_id,
        *actor.as_uuid(),
    )
    .await
    .map_err(|e| e.into_kernel_error())?
    {
        Some(SoleHolderOffer::Step(step)) => step,
        Some(SoleHolderOffer::AskToLink(holders)) => return Ok(Some(Offer::AskToLink(holders))),
        None => return Ok(None),
    };
    let (calculation, net): (Option<i32>, Option<i64>) = sqlx::query_as(concat!(
        "SELECT MAX(c.version), SUM(c.net_won)::bigint FROM payroll_draft_lines l JOIN ",
        console_payroll_adapter_postgres::calculation_in_force!("$1"),
        " WHERE l.run_id = $1",
    ))
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await
    .map_err(|_| KernelError::internal("payroll calculation unavailable"))?;
    // What the payslips will print is part of what is approved.
    let labels =
        console_payroll_adapter_postgres::lifecycle::issuance::calculation_labels_in_tx(tx, run_id)
            .await
            .map_err(|e| e.into_kernel_error())?;
    let (review_days, ttl_days) = review_settings(tx, org).await?;
    let mut recipients = independent_recipients_in_tx(
        tx,
        org,
        actor,
        HolderCapability::Feature {
            feature: Feature::PayrollRunRead,
            branch: None,
        },
    )
    .await?;
    recipients.sort_unstable();
    recipients.dedup();
    // With nobody else to tell, the approver is sent their own copy, and the notice says so.
    let self_receipt = recipients.as_slice() == [*actor.as_uuid()];
    let notice_template = if self_receipt {
        "payroll_run.sole_holder.self_receipt.v1"
    } else {
        "payroll_run.sole_holder.recorded.v1"
    };
    let payload = json!({"org_id": org, "run_id": run_id, "step_id": step.step_id, "actor": actor,
        "expected_version": version, "calculation_version": calculation, "total_net_won": net,
        "labels_hash": hash(&labels),
        "review_days": review_days, "approval_ttl_days": ttl_days, "other_eligible_holders": 0,
        "notice_count": recipients.len(), "recipients_hash": hash(&json!(recipients)),
        "self_receipt": self_receipt, "notice_template": notice_template});
    Ok(Some(Offer::Consent(
        json!({"payload_hash": hash(&payload), "payload": payload,
        "step_id": step.step_id, "recipients": recipients}),
    )))
}

async fn review_settings(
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

/// Records the sole-holder exception for the approval, with the consent recomputed in the
/// writing transaction: a run that changed since the document was read refuses as stale.
pub(super) async fn record_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    passkeys: console_platform_auth::PasskeyService,
    p: &Principal,
    run_id: Uuid,
    version: &str,
    step_up: Value,
) -> Result<Uuid, KernelError> {
    let Some(Offer::Consent(consent)) = consent(tx, p, run_id, version).await? else {
        return Err(
            KernelError::conflict("the run no longer takes a sole-holder decision")
                .with_code("approval_document_changed"),
        );
    };
    crate::wiring::orgchange_sole_holder::record_sole_holder_in_tx(
        tx,
        passkeys,
        UserId::from_uuid(*p.user_id.as_uuid()),
        consent,
        step_up,
        PAYROLL_RUN,
    )
    .await
}
