// SPDX-License-Identifier: LicenseRef-Proprietary
//! Multi-step approval route seeding, optimistic version checks, and step decisions for payroll runs.
use console_platform_authz::cedar_pbac::actions::independent_people;
use sqlx::{Postgres, Row, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::lifecycle::{LifecycleError, RunHead, overtime};

#[path = "approval_steps_policy.rs"]
mod policy;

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayrollStepDecisionOutcome {
    pub step_id: Uuid,
    pub decision: String,
    pub run_status: String,
    pub acted_as_delegate_for: Option<Uuid>,
}

#[must_use]
pub fn payroll_decision_version(
    updated_at: OffsetDateTime,
    submitted_at: Option<OffsetDateTime>,
    latest_step_decided_at: Option<OffsetDateTime>,
    latest_calc_version: Option<i32>,
) -> String {
    let stamp = updated_at
        .max(submitted_at.unwrap_or(updated_at))
        .max(latest_step_decided_at.unwrap_or(updated_at))
        .unix_timestamp_nanos();
    format!("{stamp}:{}", latest_calc_version.unwrap_or(0))
}

pub async fn load_payroll_decision_version_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
) -> Result<Option<String>, LifecycleError> {
    let row = sqlx::query(
        "SELECT r.updated_at, r.submitted_at, \
                (SELECT MAX(s.decided_at) FROM payroll_run_approval_steps s \
                 WHERE s.org_id = r.org_id AND s.run_id = r.id) AS latest_step_decided_at, \
                (SELECT MAX(c.version) FROM payroll_current_line_calculations c \
                 WHERE c.run_id = r.id) AS latest_calc_version \
         FROM payroll_draft_runs r WHERE r.org_id = $1 AND r.id = $2",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    row.map(|r| {
        Ok(payroll_decision_version(
            r.try_get("updated_at")?,
            r.try_get("submitted_at")?,
            r.try_get("latest_step_decided_at")?,
            r.try_get("latest_calc_version")?,
        ))
    })
    .transpose()
}

pub(crate) async fn seed_steps_on_submit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: &RunHead,
    submitter: Uuid,
) -> Result<(), LifecycleError> {
    policy::seed_steps_for_run_in_tx(tx, run.org_id, run.id, run.pay_date, Some(submitter)).await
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
    if let Some(refusal) =
        independent_people::refusal_in_tx(tx.as_mut(), submitted_by, input.actor).await
    {
        return Err(match refusal {
            independent_people::Refusal::IdentityUnbound => LifecycleError::IdentityUnbound,
            independent_people::Refusal::SamePerson => LifecycleError::SodViolation,
        });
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
        "SELECT EXISTS(SELECT 1 FROM payroll_run_approval_steps s \
         CROSS JOIN LATERAL public.console_decision_people($1, s.decided_by, $2) h \
         WHERE s.org_id = $1 AND s.run_id = $3 AND s.round = $4 AND s.decision <> 'PENDING' \
           AND (s.decided_by = $2 OR h.maker_person = h.checker_person))",
    )
    .bind(org_id)
    .bind(input.actor)
    .bind(input.run_id)
    .bind(latest_round)
    .fetch_one(tx.as_mut())
    .await?;
    if already_decided {
        return Err(LifecycleError::SodViolation);
    }
    let Some(step_row) = sqlx::query(
        "SELECT id, assigned_user_id, eligible_user_ids FROM payroll_run_approval_steps \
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
    let delegate_for =
        policy::resolve_delegator_in_tx(tx, org_id, input.actor, assigned, eligible.as_deref())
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
                    input.actor,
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
            let Some(reason_text) = compose_reason(input.reason_code, input.comment) else {
                return Err(LifecycleError::Validation(
                    "a reason is required to reject or return a payroll run".to_owned(),
                ));
            };
            RunHead::finalize_decision_in_tx(
                tx,
                input.run_id,
                input.actor,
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
    sqlx::query(
        "UPDATE payroll_run_approval_steps \
         SET decision = $2, decided_by = $3, acted_as_delegate_for = $4, \
             decided_at = now(), reason_code = $5, comment = $6 \
         WHERE id = $1",
    )
    .bind(step_id)
    .bind(step_decision)
    .bind(input.actor)
    .bind(delegate_for)
    .bind(reason_code)
    .bind(input.comment)
    .execute(tx.as_mut())
    .await?;
    Ok(PayrollStepDecisionOutcome {
        step_id,
        decision: step_decision.to_owned(),
        run_status: run_status.to_owned(),
        acted_as_delegate_for: delegate_for,
    })
}

#[cfg(test)]
mod tests {
    use super::payroll_decision_version;
    use time::{Duration, OffsetDateTime};

    #[test]
    fn decision_version_changes_on_step_submit_and_calc_updates() {
        let t0 = OffsetDateTime::UNIX_EPOCH;
        let t1 = t0 + Duration::seconds(5);
        let t2 = t1 + Duration::seconds(5);
        let v0 = payroll_decision_version(t0, Some(t0), None, Some(1));
        assert_ne!(
            v0,
            payroll_decision_version(t0, Some(t0), Some(t1), Some(1))
        );
        assert_ne!(v0, payroll_decision_version(t0, Some(t0), None, Some(2)));
        assert_ne!(
            payroll_decision_version(t0, Some(t1), None, Some(1)),
            payroll_decision_version(t2, Some(t1), None, Some(1))
        );
    }
}
