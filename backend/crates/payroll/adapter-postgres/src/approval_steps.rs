// SPDX-License-Identifier: LicenseRef-Proprietary
//! Multi-step approval route seeding and step decisions for payroll runs.
use console_platform_authz::cedar_pbac::actions::independent_people;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use crate::lifecycle::{LifecycleError, RunHead, decide_with_verification_in_tx, overtime};

#[path = "approval_steps_policy.rs"]
mod policy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollStepDecisionOutcome {
    pub step_id: Uuid,
    pub decision: String,
    pub run_status: String,
    pub acted_as_delegate_for: Option<Uuid>,
}

/// Seeds `payroll_run_approval_steps` when a payroll run is submitted.
pub(crate) async fn seed_steps_on_submit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: &RunHead,
) -> Result<(), LifecycleError> {
    policy::seed_steps_for_run_in_tx(tx, run.org_id, run.id, run.pay_date).await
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
///
/// Intermediate `APPROVE` leaves the run `SUBMITTED`; the final `APPROVE`
/// atomically delegates to [`decide_with_verification_in_tx`] (preserving
/// overtime, exit payment, independent-people SoD, and self-approval checks).
/// `REJECT` and `RETURN` record the step decision and transition the run back
/// to `REJECTED` so the operator can fix and resubmit.
pub async fn decide_payroll_approval_step_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
    decision: &str,
    reason_code: Option<&str>,
    comment: Option<&str>,
    verify: Option<overtime::OvertimeChecks>,
) -> Result<PayrollStepDecisionOutcome, LifecycleError> {
    let Some(run_row) = sqlx::query(
        "SELECT org_id, status, submitted_by, pay_date \
         FROM payroll_draft_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Err(LifecycleError::NotFound);
    };
    let org_id: Uuid = run_row.try_get("org_id")?;
    let status: String = run_row.try_get("status")?;
    let submitted_by: Option<Uuid> = run_row.try_get("submitted_by")?;
    let pay_date: Option<Date> = run_row.try_get("pay_date")?;
    if status != "SUBMITTED" {
        return Err(LifecycleError::InvalidState(format!(
            "cannot decide a run in status {status}"
        )));
    }
    if let Some(refusal) = independent_people::refusal_in_tx(tx.as_mut(), submitted_by, actor).await
    {
        return Err(match refusal {
            independent_people::Refusal::IdentityUnbound => LifecycleError::IdentityUnbound,
            independent_people::Refusal::SamePerson => LifecycleError::SodViolation,
        });
    }
    let already_decided: bool = sqlx::query_scalar(
        "SELECT EXISTS( \
           SELECT 1 FROM payroll_run_approval_steps s \
           CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
           WHERE s.org_id = $1 AND s.run_id = $3 AND s.decision <> 'PENDING' \
             AND (s.decided_by = $2 OR h.maker_person = h.checker_person))",
    )
    .bind(org_id)
    .bind(actor)
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if already_decided {
        return Err(LifecycleError::SodViolation);
    }

    let step_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_run_approval_steps WHERE org_id = $1 AND run_id = $2",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if step_count == 0 {
        policy::seed_steps_for_run_in_tx(tx, org_id, run_id, pay_date).await?;
    }

    let Some(step_row) = sqlx::query(
        "SELECT id, assigned_user_id FROM payroll_run_approval_steps \
         WHERE org_id = $1 AND run_id = $2 AND decision = 'PENDING' \
           AND step_kind IN ('APPROVE', 'AGREE') \
         ORDER BY step_order ASC LIMIT 1 FOR UPDATE",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Err(LifecycleError::InvalidState(
            "no pending payroll approval step awaits a decision".to_owned(),
        ));
    };
    let step_id: Uuid = step_row.try_get("id")?;
    let assigned_user_id: Option<Uuid> = step_row.try_get("assigned_user_id")?;
    let acted_as_delegate_for =
        policy::resolve_delegator_in_tx(tx, org_id, actor, assigned_user_id).await?;

    match decision {
        "APPROVE" => {
            let remaining: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM payroll_run_approval_steps \
                 WHERE org_id = $1 AND run_id = $2 AND id <> $3 \
                   AND decision = 'PENDING' AND step_kind IN ('APPROVE', 'AGREE')",
            )
            .bind(org_id)
            .bind(run_id)
            .bind(step_id)
            .fetch_one(tx.as_mut())
            .await?;
            let run_status = if remaining == 0 {
                decide_with_verification_in_tx(tx, run_id, actor, "APPROVE", comment, verify)
                    .await?;
                "APPROVED"
            } else {
                sqlx::query("UPDATE payroll_draft_runs SET updated_at = now() WHERE id = $1")
                    .bind(run_id)
                    .execute(tx.as_mut())
                    .await?;
                "SUBMITTED"
            };
            sqlx::query(
                "UPDATE payroll_run_approval_steps \
                 SET decision = 'APPROVED', decided_by = $2, acted_as_delegate_for = $3, \
                     decided_at = now(), comment = $4 \
                 WHERE id = $1",
            )
            .bind(step_id)
            .bind(actor)
            .bind(acted_as_delegate_for)
            .bind(comment)
            .execute(tx.as_mut())
            .await?;
            Ok(PayrollStepDecisionOutcome {
                step_id,
                decision: "APPROVED".to_owned(),
                run_status: run_status.to_owned(),
                acted_as_delegate_for,
            })
        }
        "REJECT" | "RETURN" => {
            let Some(reason_text) = compose_reason(reason_code, comment) else {
                return Err(LifecycleError::Validation(
                    "a reason is required to reject or return a payroll run".to_owned(),
                ));
            };
            decide_with_verification_in_tx(tx, run_id, actor, "REJECT", Some(&reason_text), None)
                .await?;
            let step_decision = if decision == "RETURN" {
                "RETURNED"
            } else {
                "REJECTED"
            };
            sqlx::query(
                "UPDATE payroll_run_approval_steps \
                 SET decision = $2, decided_by = $3, acted_as_delegate_for = $4, \
                     decided_at = now(), reason_code = $5, comment = $6 \
                 WHERE id = $1",
            )
            .bind(step_id)
            .bind(step_decision)
            .bind(actor)
            .bind(acted_as_delegate_for)
            .bind(reason_code)
            .bind(comment)
            .execute(tx.as_mut())
            .await?;
            Ok(PayrollStepDecisionOutcome {
                step_id,
                decision: step_decision.to_owned(),
                run_status: "REJECTED".to_owned(),
                acted_as_delegate_for,
            })
        }
        other => Err(LifecycleError::Validation(format!(
            "unknown decision: {other}"
        ))),
    }
}
