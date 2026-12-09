use super::*;

pub async fn submit_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
) -> Result<(), LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if run.status != "CALCULATED" {
        return Err(invalid_state("submit", &run.status));
    }
    let (open, _) = exception_counts_in_tx(tx, run_id).await?;
    if open > 0 {
        return Err(LifecycleError::ExceptionsOpen(open));
    }
    let calculated: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_current_line_calculations WHERE run_id = $1)",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if !calculated {
        return Err(LifecycleError::NothingCalculated);
    }
    sqlx::query(
        "UPDATE payroll_draft_runs \
         SET status = 'SUBMITTED', submitted_by = $2, submitted_at = now(), updated_at = now() \
         WHERE id = $1",
    )
    .bind(run_id)
    .bind(actor)
    .execute(tx.as_mut())
    .await?;
    crate::approval_steps::seed_steps_on_submit_in_tx(tx, &run).await?;
    Ok(())
}

pub async fn decide_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
    decision: &str,
    reason: Option<&str>,
) -> Result<(), LifecycleError> {
    decide_with_verification_in_tx(tx, run_id, actor, decision, reason, None).await
}

pub async fn decide_with_verification_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
    decision: &str,
    reason: Option<&str>,
    verify: Option<overtime::OvertimeChecks>,
) -> Result<(), LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if run.status != "SUBMITTED" {
        return Err(invalid_state("decide", &run.status));
    }
    if let Some(refusal) =
        console_platform_authz::cedar_pbac::actions::independent_people::refusal_in_tx(
            tx.as_mut(),
            run.submitted_by,
            actor,
        )
        .await
    {
        return Err(match refusal {
            console_platform_authz::cedar_pbac::actions::independent_people::Refusal::IdentityUnbound => LifecycleError::IdentityUnbound,
            console_platform_authz::cedar_pbac::actions::independent_people::Refusal::SamePerson => LifecycleError::SodViolation,
        });
    }
    match decision {
        "APPROVE" => {
            overtime::validate_for_approval(tx, run_id, verify).await?;
            crate::pay_groups::exit_payment_receipts::validate_release(tx, run_id, None).await?;
            sqlx::query(
                "UPDATE payroll_draft_runs \
                 SET status = 'APPROVED', decided_by = $2, decided_at = now(), \
                     decision_reason = $3, approved_by = $2, approved_at = now(), \
                     updated_at = now() \
                 WHERE id = $1",
            )
            .bind(run_id)
            .bind(actor)
            .bind(reason)
            .execute(tx.as_mut())
            .await?;
            crate::decisions_self_approval::record_if_self_prepared(tx, &run, actor).await?;
        }
        "REJECT" => {
            if reason.is_none_or(|r| r.trim().is_empty()) {
                return Err(LifecycleError::Validation(
                    "a reason is required to reject a payroll run".to_owned(),
                ));
            }
            sqlx::query(
                "UPDATE payroll_draft_runs \
                 SET status = 'REJECTED', decided_by = $2, decided_at = now(), \
                     decision_reason = $3, updated_at = now() \
                 WHERE id = $1",
            )
            .bind(run_id)
            .bind(actor)
            .bind(reason)
            .execute(tx.as_mut())
            .await?;
        }
        other => {
            return Err(LifecycleError::Validation(format!(
                "unknown decision: {other}"
            )));
        }
    }
    Ok(())
}

pub async fn withdraw_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if run.status != "REJECTED" {
        return Err(invalid_state("withdraw", &run.status));
    }
    let settlement: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_exit_payment_statements WHERE run_id=$1)",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if settlement {
        return Err(LifecycleError::InvalidState(
            "replace a rejected settlement statement from its exit case".into(),
        ));
    }
    // The rejection evidence lives in the audit trail; the columns reset so
    // the SoD CHECK admits a fresh submit/decide pair.
    sqlx::query(
        "UPDATE payroll_draft_runs \
         SET status = 'CALCULATED', submitted_by = NULL, submitted_at = NULL, \
             decided_by = NULL, decided_at = NULL, decision_reason = NULL, updated_at = now() \
         WHERE id = $1",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
