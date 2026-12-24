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
    if crate::roster::attendance_changed_in_tx(tx, run_id).await? {
        return Err(crate::roster::attendance_changed());
    }
    // Someone who joined since the calculation is on no line and in no question yet.
    crate::roster::ask_about_unlisted_days_in_tx(tx, run_id).await?;
    if exception_counts_in_tx(tx, run_id).await?.0 > 0 {
        return Err(crate::roster::days_not_listed());
    }
    verify_submit_calculation_parity_in_tx(tx, run_id).await?;
    sqlx::query(
        "UPDATE payroll_draft_runs \
         SET status = 'SUBMITTED', submitted_by = $2, submitted_at = now(), updated_at = now() \
         WHERE id = $1",
    )
    .bind(run_id)
    .bind(actor)
    .execute(tx.as_mut())
    .await?;
    crate::approval_steps::seed_steps_on_submit_in_tx(tx, &run, actor).await?;
    Ok(())
}

async fn verify_submit_calculation_parity_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), LifecycleError> {
    let line_rows = sqlx::query(
        r#"
        SELECT l.employee_id,
               l.calculation_status,
               (l.blockers ? 'RETRO_ADJUSTMENT_RECALCULATION_REQUIRED') AS has_retro_blocker,
               c.id AS calc_id,
               COALESCE(plc.retro_adjustment_won, 0) AS calc_retro_won,
               -- Stored signed: a refund is a negative deduction.
               -COALESCE((SELECT SUM((d->>'amount_won')::bigint) FROM jsonb_array_elements(plc.deductions) d
                          WHERE d->>'code' = 'PROVISIONAL_SETTLEMENT'), 0)::bigint AS calc_settlement_won
        FROM payroll_draft_lines l
        LEFT JOIN payroll_current_line_calculations c
          ON (c.org_id, c.run_id, c.line_id) = (l.org_id, l.run_id, l.id)
        LEFT JOIN payroll_line_calculations plc ON plc.id = c.id
        WHERE l.run_id = $1 AND l.calculation_status <> 'VOID'
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut has_any_calculation = false;
    let mut has_unready_line = false;
    for row in &line_rows {
        let has_retro_blocker: bool = row.try_get("has_retro_blocker")?;
        if has_retro_blocker {
            return Err(LifecycleError::InvalidState(
                "retroactive adjustment requires run recalculation before submission".into(),
            ));
        }
        let calc_id: Option<Uuid> = row.try_get("calc_id")?;
        let status: String = row.try_get("calculation_status")?;
        if calc_id.is_some() {
            has_any_calculation = true;
        }
        if status != "READY_FOR_REVIEW" || calc_id.is_none() {
            has_unready_line = true;
        }
    }

    if !has_any_calculation {
        return Err(LifecycleError::NothingCalculated);
    }
    if has_unready_line {
        return Err(LifecycleError::InvalidState(
            "all active payroll lines must be calculated and ready for review before submission"
                .into(),
        ));
    }

    let retro_after_calc: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM payroll_retro_adjustments r
            WHERE r.run_id = $1
              AND EXISTS (
                  SELECT 1 FROM payroll_draft_lines l
                  WHERE l.run_id = r.run_id AND l.employee_id = r.employee_id
                    AND l.calculation_status <> 'VOID'
              )
              AND r.created_at > (
                  SELECT MIN(c.created_at)
                  FROM payroll_current_line_calculations c
                  WHERE c.run_id = $1
              )
        )
        "#,
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if retro_after_calc {
        return Err(LifecycleError::InvalidState(
            "retroactive adjustments were recorded after the latest calculation; recalculate before submission"
                .into(),
        ));
    }

    let retro_by_employee = crate::retro::retro_totals_by_employee_in_tx(tx, run_id).await?;
    let mut seen_employees = std::collections::HashSet::with_capacity(line_rows.len());
    for row in &line_rows {
        let employee_id: Option<Uuid> = row.try_get("employee_id")?;
        let calc_retro_won: i64 = row.try_get("calc_retro_won")?;
        let calc_settlement_won: i64 = row.try_get("calc_settlement_won")?;
        let expected = employee_id.and_then(|emp_id| {
            seen_employees.insert(emp_id);
            retro_by_employee.get(&emp_id)
        });
        let expected_retro_won = expected.map_or(0, |adj| adj.retro.total_gross_delta_won);
        // A calculation by a release that did not apply settlements would pay without the refund.
        let expected_settlement_won = expected.map_or(0, |adj| adj.provisional_settlement_won);
        if calc_settlement_won != expected_settlement_won {
            return Err(LifecycleError::InvalidState(
                "calculated provisional settlement does not match the recorded settlements; recalculate before submission"
                    .into(),
            ));
        }
        if calc_retro_won != expected_retro_won {
            return Err(LifecycleError::InvalidState(
                "calculated retroactive adjustment does not match persisted retroactive adjustments; recalculate before submission"
                    .into(),
            ));
        }
    }
    for (emp_id, adj) in &retro_by_employee {
        if (adj.retro.total_gross_delta_won != 0 || adj.provisional_settlement_won != 0)
            && !seen_employees.contains(emp_id)
        {
            return Err(LifecycleError::InvalidState(
                "persisted retroactive adjustment has no matching calculated payroll line; recalculate before submission"
                    .into(),
            ));
        }
    }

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
    crate::approval_steps::decide_payroll_approval_step_in_tx(
        tx,
        crate::approval_steps::PayrollStepDecisionInput {
            run_id,
            actor,
            decision,
            reason_code: None,
            comment: reason,
            expected_step_id: None,
            expected_version: None,
            verify,
            // No caller of this path carries a passkey assertion.
            step_up_verified: false,
        },
    )
    .await
    .map(|_| ())
}

impl RunHead {
    /// Internal run-status finalizer callable only from `approval_steps` once
    /// the final approval step approves or any step rejects/returns.
    /// `sole_holder`: the recorded exception that lets the submitter approve.
    pub(crate) async fn finalize_decision_in_tx(
        tx: &mut Transaction<'_, Postgres>,
        run_id: Uuid,
        (actor, sole_holder): (Uuid, Option<Uuid>),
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
        use console_platform_authz::cedar_pbac::actions::independent_people::{
            Refusal, refusal_in_tx,
        };
        match refusal_in_tx(tx.as_mut(), run.submitted_by, actor).await {
            Some(Refusal::IdentityUnbound) => return Err(LifecycleError::IdentityUnbound),
            Some(Refusal::SamePerson) if sole_holder.is_none() || decision != "APPROVE" => {
                return Err(LifecycleError::SodViolation);
            }
            _ => {}
        }
        match decision {
            "APPROVE" => {
                overtime::validate_for_approval(tx, run_id, verify).await?;
                crate::pay_groups::exit_payment_receipts::validate_release(tx, run_id, None)
                    .await?;
                sqlx::query(
                    "UPDATE payroll_draft_runs \
                     SET status = 'APPROVED', decided_by = $2, decided_at = now(), \
                         decision_reason = $3, approved_by = $2, approved_at = now(), \
                         updated_at = now(), sole_holder_exception_id = $4 \
                     WHERE id = $1",
                )
                .bind(run_id)
                .bind(actor)
                .bind(reason)
                .bind(sole_holder)
                .execute(tx.as_mut())
                .await?;
                crate::decisions_self_approval::record_if_self_prepared(tx, &run, actor).await;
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
}

/// Why the run cannot go back to calculation, if it cannot. It goes back when rejected, or when
/// submitted on closed attendance that changed since, which nobody can approve; a settlement
/// statement's run never does.
pub(crate) async fn withdraw_refusal_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    status: &str,
) -> Result<Option<LifecycleError>, LifecycleError> {
    let stuck =
        status == "SUBMITTED" && crate::roster::attendance_changed_in_tx(tx, run_id).await?;
    if status != "REJECTED" && !stuck {
        return Ok(Some(invalid_state("withdraw", status)));
    }
    let settlement: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_exit_payment_statements WHERE run_id=$1)",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(settlement.then(|| {
        LifecycleError::InvalidState(
            "replace a rejected settlement statement from its exit case".into(),
        )
    }))
}

pub async fn withdraw_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if let Some(refusal) = withdraw_refusal_in_tx(tx, run_id, &run.status).await? {
        return Err(refusal);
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
