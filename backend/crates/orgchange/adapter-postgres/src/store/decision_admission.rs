// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;
use console_orgchange_domain::{StepDecisionCommand, decision_version};
use console_platform_authz::cedar_pbac::actions::org_change_step_decide;
use console_settings_domain::code_lists::ReasonDomain;

/// The version a decision, an edit or a reader of the change names.
pub(super) async fn version_in_tx(tx: Tx<'_, '_>, id: Uuid) -> Result<String, PgOrgChangeError> {
    let changed: OffsetDateTime = sqlx::query_scalar(
        "SELECT greatest(r.updated_at, max(s.decided_at)) FROM org_change_requests r \
         LEFT JOIN org_change_approval_steps s ON s.request_id=r.id WHERE r.id=$1 GROUP BY r.updated_at",
    ).bind(id).fetch_one(tx.as_mut()).await?;
    Ok(decision_version(changed, None))
}

/// A choice about the access, made while the change is being approved: whoever read it before may not decide on it now.
pub(super) async fn access_chosen(
    tx: Tx<'_, '_>,
    (org, actor): (OrgId, UserId),
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), PgOrgChangeError> {
    sqlx::query("UPDATE org_change_requests SET updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(tx.as_mut())
        .await?;
    insert_event(tx, org, id, actor, "access.choose", None, None, None, now).await
}

pub(super) async fn admit(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    id: Uuid,
    request: &RequestRow,
    command: &StepDecisionCommand,
) -> Result<(), PgOrgChangeError> {
    let facts =
        super::step_decision_facts_in_tx(tx, org, actor, super::StepDecisionScope::Request(id))
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| KernelError::not_found("org change not found"))?
            .decision;
    if !facts.holds_permission {
        org_change_step_decide::enforce(
            &actor.to_string(),
            &org.to_string(),
            &org.to_string(),
            facts,
        )?;
    }
    if request.status == OrgChangeStatus::Cancelled {
        return Err(KernelError::conflict("org change was cancelled")
            .with_code("lifecycle.refuse.withdrawn")
            .into());
    }
    let version = version_in_tx(tx, id).await?;
    if command
        .expected_version
        .as_ref()
        .is_some_and(|expected| expected != &version)
    {
        return Err(PgOrgChangeError::StaleVersion(version));
    }
    if command.step_up.is_some()
        && command.approved
        && !command.returned
        && command.through_step.is_none()
        && super::sole_holder_eligibility_in_tx(tx, org, actor, id)
            .await?
            .is_some()
    {
        return Ok(());
    }
    org_change_step_decide::enforce(
        &actor.to_string(),
        &org.to_string(),
        &org.to_string(),
        org_change_step_decide::Facts {
            merge_requested: command.through_step.is_some(),
            ..facts
        },
    )?;
    Ok(())
}

/// The rules every decision route shares once the decider is admitted: a return needs
/// the tenant policy's leave and a catalog reason, the sole-holder path needs the
/// decider's acknowledgement, and an ordinary approval needs the passkey step-up the
/// tenant requires.
pub(super) async fn decision_rules(
    tx: Tx<'_, '_>,
    org: OrgId,
    command: &StepDecisionCommand,
) -> Result<(), PgOrgChangeError> {
    if command.returned {
        let allowed: Option<bool> = sqlx::query_scalar(
            "SELECT allow_return FROM approval_policies \
             WHERE org_id = $1 AND doc_class = 'org_structure' AND active = true \
             ORDER BY version DESC LIMIT 1",
        )
        .bind(*org.as_uuid())
        .fetch_optional(tx.as_mut())
        .await?;
        if allowed == Some(false) {
            return Err(KernelError::validation(
                "this tenant's approval policy does not take returns",
            )
            .with_code("approval_return_not_allowed")
            .with_field("decision")
            .into());
        }
        let code = command.reason_code.as_deref().ok_or_else(|| {
            KernelError::validation("reason_code: a return names its reason")
                .with_code("reason_code_required")
                .with_field("reason_code")
        })?;
        console_settings_adapter_postgres::validate_reason_in_tx(
            tx.as_mut(),
            org,
            ReasonDomain::ApprovalReturn,
            code,
            memo_as_note(command),
        )
        .await?;
        return Ok(());
    }
    if !command.approved {
        // A rejection may go without a reason (the released client sends none), but a
        // reason it names must be an active rejection reason.
        if let Some(code) = command.reason_code.as_deref() {
            console_settings_adapter_postgres::validate_reason_in_tx(
                tx.as_mut(),
                org,
                ReasonDomain::OrgChangeReject,
                code,
                memo_as_note(command),
            )
            .await?;
        }
        return Ok(());
    }
    if command.step_up.is_some() {
        if !command.sole_holder_acknowledged {
            // A client released before the acknowledgement has no control for it: the
            // message, which it shows, tells it to reload.
            return Err(KernelError::validation(
                "deciding alone needs your acknowledgement; reload the page, confirm it and decide again",
            )
            .with_code("acknowledge_sole_holder")
            .with_field("sole_holder_acknowledged")
            .into());
        }
        return Ok(());
    }
    if !command.step_up_verified && step_up_required_in_tx(tx, org).await? {
        return Err(
            KernelError::validation("approval requires a fresh passkey step-up")
                .with_code("passkey_step_up_required")
                .into(),
        );
    }
    Ok(())
}

/// The memo holds a reason's note, and on the approvals console the decider's opinion
/// too, which can take it past a note's length: only whether there is one counts here,
/// and decide bounds the memo.
fn memo_as_note(command: &StepDecisionCommand) -> Option<&'static str> {
    command
        .memo
        .as_deref()
        .filter(|memo| !memo.trim().is_empty())
        .map(|_| "memo")
}

/// Whether the tenant approves org changes only with a fresh passkey step-up.
///
/// # Errors
/// Database or settings failures.
pub async fn step_up_required_in_tx(tx: Tx<'_, '_>, org: OrgId) -> Result<bool, PgOrgChangeError> {
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await?;
    let key = SettingKey::ApprovalStepUpOrgStructure;
    let resolved =
        console_settings_adapter_postgres::resolve_in_tx(tx.as_mut(), org, &[key], None, now)
            .await?;
    Ok(matches!(
        resolved.get(&key),
        Some(Ok(v)) if matches!(v.value, console_settings_domain::SettingValue::Bool(true))
    ))
}

impl PgOrgChangeStore {
    /// Refuses, exactly as for an unknown id, a request `actor` neither reads nor may decide,
    /// without locking it. A caller confined to its grants calls it before deciding.
    pub async fn reveal_decision(&self, actor: UserId, id: Uuid) -> Result<(), PgOrgChangeError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let scope = super::StepDecisionScope::Request(id);
                if super::step_decision_facts_in_tx(tx, org, actor, scope)
                    .await?
                    .iter()
                    .any(|f| f.read || f.decision.holds_permission)
                {
                    Ok(())
                } else {
                    Err(KernelError::not_found("org-change request was not found").into())
                }
            })
        })
        .await
    }
}
