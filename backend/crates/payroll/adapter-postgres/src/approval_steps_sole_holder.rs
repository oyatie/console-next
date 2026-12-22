// SPDX-License-Identifier: LicenseRef-Proprietary
//! The only holder of payroll approval approves a run they prepared, as org change lets its
//! only holder decide: on a governed exception recorded with a passkey step-up and an
//! acknowledgement, kept on the step and the run, and reviewed after. Nobody waits on a
//! grant's age here; anyone else who could decide the step ends the offer, and one who could
//! once their account is linked to their person ends it too, named so they can be asked.
use console_platform_authz::cedar_pbac::actions::independent_people::{Refusal, refusal_in_tx};
use console_platform_db::settings_read::{SettingKey, SettingValue, resolve_in_tx};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::delegation::{decides_in_tx, required_grant};
use super::{PayrollStepDecisionInput, PayrollStepDecisionOutcome};
use crate::lifecycle::LifecycleError;

/// The pending step `actor` could approve only as the sole holder, with the round it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoleHolderStep {
    pub step_id: Uuid,
    pub round: i16,
}

/// What the only holder of a step is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoleHolderOffer {
    /// Nobody else could decide the step: it is decided on a recorded exception.
    Step(SoleHolderStep),
    /// These holders could decide it once their accounts are linked to their person records.
    AskToLink(Vec<Uuid>),
}

/// `Some` when `actor` holds payroll approval for the run, is linked to a person, may not
/// decide it otherwise (they submitted it, or decided an earlier step of this round), and
/// the tenant lets a sole holder decide: the step when nobody else could decide it, or the
/// unlinked holders who could once linked.
pub async fn sole_holder_step_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
) -> Result<Option<SoleHolderOffer>, LifecycleError> {
    let Some((org, submitted_by)): Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT org_id, submitted_by FROM payroll_draft_runs WHERE id = $1 AND status = 'SUBMITTED'",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Ok(None);
    };
    let Some((step_id, round, role_key)): Option<(Uuid, i16, String)> = sqlx::query_as(
        "SELECT id, round, role_key FROM payroll_run_approval_steps \
         WHERE org_id = $1 AND run_id = $2 AND decision = 'PENDING' AND step_kind IN ('APPROVE', 'AGREE') \
           AND round = (SELECT MAX(round) FROM payroll_run_approval_steps WHERE org_id = $1 AND run_id = $2) \
         ORDER BY step_order LIMIT 1",
    )
    .bind(org)
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Ok(None);
    };
    let grant = required_grant(&role_key);
    let needs_exception = match refusal_in_tx(tx.as_mut(), submitted_by, actor).await {
        Some(Refusal::IdentityUnbound) => return Ok(None),
        Some(Refusal::SamePerson) => true,
        None => say_in_round(tx, (org, run_id, round), None, actor).await?.0,
    };
    if !needs_exception
        || !allowed_in_tx(tx, org).await?
        || !decides_in_tx(tx, org, run_id, actor, grant).await?
    {
        return Ok(None);
    }
    let mut unlinked = Vec::new();
    for user in candidates_in_tx(tx, org, actor).await? {
        let refusal = refusal_in_tx(tx.as_mut(), submitted_by, user).await;
        if matches!(refusal, None | Some(Refusal::IdentityUnbound))
            && !say_in_round(tx, (org, run_id, round), None, user).await?.0
            && decides_in_tx(tx, org, run_id, user, grant).await?
        {
            if refusal.is_none() {
                return Ok(None);
            }
            unlinked.push(user);
        }
    }
    Ok(Some(if unlinked.is_empty() {
        SoleHolderOffer::Step(SoleHolderStep { step_id, round })
    } else {
        SoleHolderOffer::AskToLink(unlinked)
    }))
}

/// Whether `user` could decide a step of `run_id` with role key `role_key` now, as the step's
/// decision checks it: the grant the key names over the run, and the run's own authority.
pub async fn decides_step_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run_id: Uuid,
    user: Uuid,
    role_key: &str,
) -> Result<bool, LifecycleError> {
    decides_in_tx(tx, org, run_id, user, required_grant(role_key)).await
}

/// Decides the step on the recorded exception `exception`, which must be this run's
/// sole-holder exception, requested by `input.actor` and consumed.
pub async fn decide_as_sole_holder_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    input: PayrollStepDecisionInput<'_>,
    exception: Uuid,
) -> Result<PayrollStepDecisionOutcome, LifecycleError> {
    let recorded: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM governed_exceptions WHERE id = $1 AND rule_code = 'PAYROLL_RUN_SOLE_HOLDER' \
           AND subject_type = 'PAYROLL_RUN' AND subject_id = $2 AND requested_by = $3 \
           AND fallback_kind = 'SOLE_HOLDER' AND consumed_at IS NOT NULL)",
    )
    .bind(exception)
    .bind(input.run_id)
    .bind(input.actor)
    .fetch_one(tx.as_mut())
    .await?;
    if !recorded || !input.decision.eq_ignore_ascii_case("APPROVE") {
        return Err(LifecycleError::SodViolation);
    }
    super::decide_in_tx(tx, input, Some(exception)).await
}

/// A step's decision: what was decided, by whom, on behalf of whom, why, and the note.
pub(super) type StepDecision<'a> = (
    &'a str,
    Uuid,
    Option<Uuid>,
    Option<&'a str>,
    Option<&'a str>,
);

/// Writes a step's decision. The receipt column is named only on the exception path: the
/// runtime role may update it, but an ordinary decision has no reason to touch it.
pub(super) async fn write_step_decision(
    tx: &mut Transaction<'_, Postgres>,
    step_id: Uuid,
    (decision, actor, delegate_for, reason_code, comment): StepDecision<'_>,
    sole_holder: Option<Uuid>,
) -> Result<(), LifecycleError> {
    let sql = if sole_holder.is_some() {
        "UPDATE payroll_run_approval_steps \
         SET decision = $2, decided_by = $3, acted_as_delegate_for = $4, \
             decided_at = now(), reason_code = $5, comment = $6, sole_holder_exception_id = $7 \
         WHERE id = $1"
    } else {
        "UPDATE payroll_run_approval_steps \
         SET decision = $2, decided_by = $3, acted_as_delegate_for = $4, \
             decided_at = now(), reason_code = $5, comment = $6 \
         WHERE id = $1"
    };
    let query = sqlx::query(sql)
        .bind(step_id)
        .bind(decision)
        .bind(actor)
        .bind(delegate_for)
        .bind(reason_code)
        .bind(comment);
    match sole_holder {
        Some(exception_id) => query.bind(exception_id),
        None => query,
    }
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Whether `user`, on any of their accounts, decided a step of the round or had one decided for
/// them, and whether that is unknown for some step because its decider's, or the delegator's,
/// account is not linked to its person. `before` limits it to the steps ahead of that one.
pub(super) async fn say_in_round(
    tx: &mut Transaction<'_, Postgres>,
    (org, run_id, round): (Uuid, Uuid, i16),
    before: Option<i32>,
    user: Uuid,
) -> Result<(bool, bool), sqlx::Error> {
    sqlx::query_as(
        "SELECT COALESCE(bool_or(s.decided_by = $4 OR s.acted_as_delegate_for = $4 \
                  OR h.maker_person = h.checker_person OR d.maker_person = d.checker_person), false), \
                COALESCE(bool_or((s.decided_by IS NOT NULL AND h.maker_person IS NULL) \
                  OR (s.acted_as_delegate_for IS NOT NULL AND d.maker_person IS NULL)), false) \
         FROM payroll_run_approval_steps s \
         LEFT JOIN LATERAL public.console_decision_people($1, s.decided_by, $4) h ON true \
         LEFT JOIN LATERAL public.console_decision_people($1, s.acted_as_delegate_for, $4) d \
           ON s.acted_as_delegate_for IS NOT NULL \
         WHERE s.org_id = $1 AND s.run_id = $2 AND s.round = $3 AND s.decision <> 'PENDING' \
           AND ($5::int IS NULL OR s.step_order < $5)",
    )
    .bind(org)
    .bind(run_id)
    .bind(round)
    .bind(user)
    .bind(before)
    .fetch_one(tx.as_mut())
    .await
}

/// [`say_in_round`] over the steps of `step`'s round ahead of it.
///
/// # Errors
/// Database errors, and no such step.
pub async fn say_before_step_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    step: Uuid,
    user: Uuid,
) -> Result<(bool, bool), sqlx::Error> {
    let (org, run, round, order): (Uuid, Uuid, i16, i32) = sqlx::query_as(
        "SELECT org_id, run_id, round, step_order FROM payroll_run_approval_steps WHERE id = $1",
    )
    .bind(step)
    .fetch_one(tx.as_mut())
    .await?;
    say_in_round(tx, (org, run, round), Some(order), user).await
}

/// Whether the tenant lets a sole holder decide alone, with a step-up and a notice.
async fn allowed_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<bool, LifecycleError> {
    let now: time::OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await?;
    let key = SettingKey::AuthzSoleHolderMode;
    let resolved = resolve_in_tx(
        tx.as_mut(),
        console_kernel_core::OrgId::from_uuid(org),
        &[key],
        None,
        now,
    )
    .await
    .map_err(|err| {
        LifecycleError::InvalidState(format!("sole-holder setting unavailable: {err}"))
    })?;
    Ok(
        matches!(resolved.get(&key), Some(Ok(v)) if v.value == SettingValue::Code("step_up_notice_review")),
    )
}

/// Everyone who might decide a payroll step: a superset the decision check narrows.
async fn candidates_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
) -> Result<Vec<Uuid>, LifecycleError> {
    Ok(sqlx::query_scalar(
        "SELECT u.id FROM users u WHERE u.org_id = $1 AND u.is_active AND u.id <> $2 \
         AND (u.is_tenant_ops OR EXISTS (SELECT 1 FROM access_grants g \
           JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id \
           JOIN access_role_lines l ON l.org_id = r.org_id AND l.role_id = r.id AND l.version = r.version \
           WHERE g.org_id = u.org_id AND g.account_id = u.id AND g.status = 'ACTIVE' AND r.status = 'ACTIVE' \
             AND g.valid_from <= now() AND (g.valid_to IS NULL OR g.valid_to > now()) AND l.domain = 'pay'))",
    )
    .bind(org)
    .bind(actor)
    .fetch_all(tx.as_mut())
    .await?)
}
