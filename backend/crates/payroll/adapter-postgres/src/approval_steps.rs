// SPDX-License-Identifier: LicenseRef-Proprietary
//! Multi-step approval route seeding, optimistic version checks, and step decisions for payroll runs.
use console_platform_authz::cedar_pbac::actions::independent_people;
use sqlx::{Postgres, Row, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::lifecycle::{LifecycleError, RunHead, overtime};

#[path = "approval_steps_delegation.rs"]
mod delegation;
#[path = "approval_steps_policy.rs"]
mod policy;
#[path = "approval_steps_sole_holder.rs"]
mod sole_holder;

pub use delegation::holds_grant;
pub use sole_holder::{
    SoleHolderOffer, SoleHolderStep, decide_as_sole_holder_in_tx, run_deciders_in_tx,
    sole_holder_step_in_tx,
};

/// Today on the KST calendar: the one clock payroll approval dates and
/// delegation windows follow, whatever the database session's time zone.
#[must_use]
pub fn today_kst() -> Date {
    OffsetDateTime::now_utc()
        .to_offset(time::macros::offset!(+9))
        .date()
}

/// Whether `user` holds payroll authority to decide the whole run now: tenant-wide, or over
/// its pay group and every line of it. The decision write re-checks this in its own
/// transaction, since a line can move out of a scoped approver's reach after admission.
pub async fn decides_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    user: Uuid,
) -> Result<bool, LifecycleError> {
    delegation::decides_in_tx(tx, org_id, run_id, user, None).await
}

/// The grant a step's role key names, when it names one.
#[must_use]
pub fn step_required_grant(role_key: &str) -> Option<&str> {
    delegation::required_grant(role_key)
}

#[derive(Debug, Clone, Copy)]
pub struct PayrollStepDecisionInput<'a> {
    pub run_id: Uuid,
    pub actor: Uuid,
    pub decision: &'a str,
    pub reason_code: Option<&'a str>,
    pub comment: Option<&'a str>,
    pub expected_step_id: Option<Uuid>,
    pub expected_version: Option<&'a str>,
    pub verify: Option<overtime::OvertimeChecks>,
    /// The caller verified a fresh passkey step-up for this decision.
    pub step_up_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollStepDecisionOutcome {
    pub step_id: Uuid,
    pub decision: String,
    pub run_status: String,
    pub acted_as_delegate_for: Option<Uuid>,
}

#[path = "approval_steps_version.rs"]
mod version;
pub use version::{load_payroll_decision_version_in_tx, payroll_decision_version};

pub(crate) async fn seed_steps_on_submit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: &RunHead,
    submitter: Uuid,
) -> Result<(), LifecycleError> {
    policy::seed_steps_for_run_in_tx(tx, run.org_id, run.id, run.pay_date, Some(submitter)).await
}

/// Seeds approval route steps immediately when an `EXIT_SETTLEMENT` run is created
/// directly in `SUBMITTED` state.
pub(crate) async fn seed_steps_for_exit_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    pay_date: Option<Date>,
    submitter: Uuid,
) -> Result<(), LifecycleError> {
    policy::seed_steps_for_run_in_tx(tx, org_id, run_id, pay_date, Some(submitter)).await
}

fn compose_reason(reason_code: Option<&str>, comment: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = [reason_code.unwrap_or(""), comment.unwrap_or("")]
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(": "))
}

/// Decides the current pending approval step of a `SUBMITTED` payroll run.
pub async fn decide_payroll_approval_step_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    input: PayrollStepDecisionInput<'_>,
) -> Result<PayrollStepDecisionOutcome, LifecycleError> {
    decide_in_tx(tx, input, None).await
}

/// `sole_holder`: a recorded sole-holder exception lets the submitter, or the decider of an
/// earlier step, decide; an unlinked account still may not.
async fn decide_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    input: PayrollStepDecisionInput<'_>,
    sole_holder: Option<Uuid>,
) -> Result<PayrollStepDecisionOutcome, LifecycleError> {
    let Some(run_row) = sqlx::query(
        "SELECT org_id, status, submitted_by, pay_date, updated_at, submitted_at \
         FROM payroll_draft_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(input.run_id)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Err(LifecycleError::NotFound);
    };
    let org_id: Uuid = run_row.try_get("org_id")?;
    // Read in the write transaction, so a setting turned on after the caller's read still holds.
    if input.decision.trim().eq_ignore_ascii_case("APPROVE")
        && !input.step_up_verified
        && policy::step_up_required_in_tx(tx, org_id).await?
    {
        return Err(LifecycleError::StepUpRequired);
    }
    if input.decision.trim().eq_ignore_ascii_case("APPROVE")
        && crate::roster::attendance_changed_in_tx(tx, input.run_id).await?
    {
        return Err(crate::roster::attendance_changed());
    }
    let status: String = run_row.try_get("status")?;
    let submitted_by: Option<Uuid> = run_row.try_get("submitted_by")?;
    let pay_date: Option<Date> = run_row.try_get("pay_date")?;
    if let Some(expected_version) = input.expected_version {
        let (latest_decided, latest_calc): (Option<OffsetDateTime>, Option<i32>) = sqlx::query_as(
            "SELECT (SELECT MAX(s.decided_at) FROM payroll_run_approval_steps s \
                     WHERE s.org_id = $1 AND s.run_id = $2), \
                    (SELECT MAX(c.version) FROM payroll_current_line_calculations c \
                     WHERE c.run_id = $2)",
        )
        .bind(org_id)
        .bind(input.run_id)
        .fetch_one(tx.as_mut())
        .await?;
        let current = payroll_decision_version(
            run_row.try_get("updated_at")?,
            run_row.try_get("submitted_at")?,
            latest_decided,
            latest_calc,
        );
        if current != expected_version {
            return Err(LifecycleError::StaleVersion);
        }
    }
    if status != "SUBMITTED" {
        return Err(LifecycleError::InvalidState(format!(
            "cannot decide a run in status {status}"
        )));
    }
    match independent_people::refusal_in_tx(tx.as_mut(), submitted_by, input.actor).await {
        Some(independent_people::Refusal::IdentityUnbound) => {
            return Err(LifecycleError::IdentityUnbound);
        }
        Some(independent_people::Refusal::SamePerson) if sole_holder.is_none() => {
            return Err(LifecycleError::SodViolation);
        }
        _ => {}
    }
    let mut latest_round: i16 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(round), 0)::smallint FROM payroll_run_approval_steps \
         WHERE org_id = $1 AND run_id = $2",
    )
    .bind(org_id)
    .bind(input.run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if latest_round == 0 {
        if input.expected_step_id.is_some() {
            return Err(LifecycleError::StaleVersion);
        }
        policy::seed_steps_for_run_in_tx(tx, org_id, input.run_id, pay_date, submitted_by).await?;
        latest_round = 1;
    }
    let already_decided: bool = sqlx::query_scalar(
        "SELECT EXISTS( \
           SELECT 1 FROM payroll_run_approval_steps s \
           CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
           LEFT JOIN LATERAL public.console_decision_people($1, s.acted_as_delegate_for, $2) hd \
             ON s.acted_as_delegate_for IS NOT NULL \
           WHERE s.org_id = $1 AND s.run_id = $3 AND s.round = $4 AND s.decision <> 'PENDING' \
             AND (s.decided_by = $2 OR s.acted_as_delegate_for = $2 \
                  OR (h.maker_person IS NOT NULL AND h.maker_person = h.checker_person) \
                  OR (hd.maker_person IS NOT NULL AND hd.maker_person = hd.checker_person)) \
         )",
    )
    .bind(org_id)
    .bind(input.actor)
    .bind(input.run_id)
    .bind(latest_round)
    .fetch_one(tx.as_mut())
    .await?;
    if already_decided && sole_holder.is_none() {
        return Err(LifecycleError::SodViolation);
    }
    let Some(step_row) = sqlx::query(
        "SELECT id, assigned_user_id, eligible_user_ids, role_key FROM payroll_run_approval_steps \
         WHERE org_id = $1 AND run_id = $2 AND round = $3 AND decision = 'PENDING' \
           AND step_kind IN ('APPROVE', 'AGREE') ORDER BY step_order ASC LIMIT 1 FOR UPDATE",
    )
    .bind(org_id)
    .bind(input.run_id)
    .bind(latest_round)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Err(if input.expected_step_id.is_some() {
            LifecycleError::StaleVersion
        } else {
            LifecycleError::InvalidState(
                "no pending payroll approval step awaits a decision".into(),
            )
        });
    };
    let step_id: Uuid = step_row.try_get("id")?;
    if input.expected_step_id.is_some_and(|exp| exp != step_id) {
        return Err(LifecycleError::StaleVersion);
    }
    let assigned: Option<Uuid> = step_row.try_get("assigned_user_id")?;
    let eligible: Option<Vec<Uuid>> = step_row.try_get("eligible_user_ids")?;
    let role_key: String = step_row.try_get("role_key")?;
    let delegate_for = delegation::resolve_delegator_in_tx(
        tx,
        org_id,
        input.actor,
        input.run_id,
        (latest_round, submitted_by),
        delegation::StepHolders {
            assigned,
            eligible: eligible.as_deref(),
            role_key: &role_key,
        },
    )
    .await?;
    let (step_decision, run_status, reason_code) = match input.decision {
        "APPROVE" => {
            let remaining: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM payroll_run_approval_steps \
                 WHERE org_id = $1 AND run_id = $2 AND round = $3 AND id <> $4 \
                   AND decision = 'PENDING' AND step_kind IN ('APPROVE', 'AGREE')",
            )
            .bind(org_id)
            .bind(input.run_id)
            .bind(latest_round)
            .bind(step_id)
            .fetch_one(tx.as_mut())
            .await?;
            let next_status = if remaining == 0 {
                RunHead::finalize_decision_in_tx(
                    tx,
                    input.run_id,
                    (input.actor, sole_holder),
                    "APPROVE",
                    input.comment,
                    input.verify,
                )
                .await?;
                "APPROVED"
            } else {
                sqlx::query("UPDATE payroll_draft_runs SET updated_at = now() WHERE id = $1")
                    .bind(input.run_id)
                    .execute(tx.as_mut())
                    .await?;
                "SUBMITTED"
            };
            ("APPROVED", next_status, None)
        }
        "REJECT" | "RETURN" => {
            policy::refuse_disabled_return_in_tx(tx, org_id, input.decision).await?;
            let Some(reason_text) = compose_reason(input.reason_code, input.comment) else {
                return Err(LifecycleError::Validation(
                    "a reason is required to reject or return a payroll run".to_owned(),
                ));
            };
            RunHead::finalize_decision_in_tx(
                tx,
                input.run_id,
                (input.actor, None),
                "REJECT",
                Some(&reason_text),
                None,
            )
            .await?;
            let sd = if input.decision == "RETURN" {
                "RETURNED"
            } else {
                "REJECTED"
            };
            (sd, "REJECTED", input.reason_code)
        }
        other => {
            return Err(LifecycleError::Validation(format!(
                "unknown decision: {other}"
            )));
        }
    };
    let decided = (
        step_decision,
        input.actor,
        delegate_for,
        reason_code,
        input.comment,
    );
    sole_holder::write_step_decision(tx, step_id, decided, sole_holder).await?;
    Ok(PayrollStepDecisionOutcome {
        step_id,
        decision: step_decision.to_owned(),
        run_status: run_status.to_owned(),
        acted_as_delegate_for: delegate_for,
    })
}
