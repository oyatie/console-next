// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub async fn calculate_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<CalculationOutcome, LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if run.status != "ATTENDANCE_CLOSED" && run.status != "CALCULATED" {
        return Err(invalid_state("calculate", &run.status));
    }
    // Employee premiums are assessed on the period end and employer premiums on the attribution
    // month; a run whose two fall in different years would mix two years' rates.
    if let Some(month) = run.attribution_month.as_deref()
        && !month.starts_with(&format!("{}-", run.period_end.year()))
    {
        return Err(LifecycleError::Validation(format!(
            "ASSESSMENT_YEAR_SPLIT: the base period ends {} but the attribution month is {month}. \
             Employee premiums are assessed on the period end and employer premiums on the \
             attribution month, so this run would mix two years' rates. Set the pay group's \
             base_period to end in the attribution month: start_day FIRST with month_offset 0, \
             or a numbered start_day with month_offset -1. The setting applies to runs created \
             after the change; this run keeps its period.",
            run.period_end
        )));
    }
    // The transient state is real: any concurrent reader inside this
    // transaction window sees CALCULATING.
    sqlx::query(
        "UPDATE payroll_draft_runs SET status = 'CALCULATING', updated_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;

    let version: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) + 1 FROM payroll_line_calculations WHERE run_id = $1",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;

    let lines = sqlx::query(
        "SELECT l.id, employee_id, employee_display_name, gross_pay_source_present, \
                nts_tax_row_status, overtime_hours::float8 AS overtime_hours, \
                source_data_import_row_ids, \
                coalesce(l.employer_assessment_entity_id=l.legal_entity_id AND l.employer_assessment_workplace_id=l.workplace_id \
                  AND l.employer_assessment_month=coalesce(r.attribution_month,date_trunc('month',r.period_end)::date),false) AS matches_insurance, \
                (SELECT w.figures FROM payroll_wage_sources w WHERE w.org_id=l.org_id \
                 AND w.run_id=l.run_id AND w.employee_id=l.employee_id ORDER BY revision DESC LIMIT 1) AS wage_source \
         FROM payroll_draft_lines l JOIN payroll_draft_runs r ON r.id=l.run_id AND r.org_id=l.org_id WHERE l.run_id = $1 AND calculation_status <> 'VOID' \
         ORDER BY employee_company, employee_display_name, id FOR UPDATE",
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut calculated: i64 = 0;
    let mut blocked: i64 = 0;
    let mut exceptions_created: i64 = 0;

    for row in &lines {
        let line_id: Uuid = row.try_get("id")?;
        let employee_id: Option<Uuid> = row.try_get("employee_id")?;
        let display_name: String = row.try_get("employee_display_name")?;
        let gross_present: bool = row.try_get("gross_pay_source_present")?;
        let nts_status: String = row.try_get("nts_tax_row_status")?;
        let overtime_hours: Option<f64> = row.try_get("overtime_hours")?;
        let import_row_ids: Vec<Uuid> = row.try_get("source_data_import_row_ids")?;

        let mut blockers: Vec<String> = Vec::new();
        if !gross_present {
            blockers.push("GROSS_PAY_SOURCE_MISSING".to_owned());
        }
        if nts_status != "VERIFIED_SOURCE_ROW" {
            blockers.push("NTS_TAX_ROW_UNVERIFIED".to_owned());
        }

        let verified: Option<Value> = row.try_get("wage_source")?;
        if verified
            .as_ref()
            .and_then(|source| source.get("annex_pay_date"))
            .and_then(Value::as_str)
            .is_some_and(|day| day != run.pay_date.unwrap_or(run.period_end).to_string())
        {
            blockers.push("ANNEX_PAY_DATE_CHANGED".to_owned());
        }
        let annex_url = verified
            .as_ref()
            .and_then(|source| source.get("annex_source_url"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let employer =
            employer_source::for_calculation(verified.as_ref(), row.try_get("matches_insurance")?);
        let itemized = verified
            .as_ref()
            .is_some_and(|source| source.get("reconciliation").is_some());
        let mut amounts: Option<SourceAmounts> = None;
        if blockers.is_empty() {
            let canonical_rows: Vec<Value> = if let Some(figures) = verified {
                vec![json!({ "payroll": figures })]
            } else if import_row_ids.is_empty() {
                Vec::new()
            } else {
                sqlx::query_scalar("SELECT canonical_row FROM data_import_rows WHERE id = ANY($1)")
                    .bind(&import_row_ids)
                    .fetch_all(tx.as_mut())
                    .await?
            };
            // The readiness flags promised a verified source; if the linked
            // ledger rows carry no payroll figures (NOT_MATERIALIZED) or two
            // different figure sets (CONFLICTING), that is a truthful blocker
            // — never an estimate, never an arbitrary pick.
            match select_source_amounts(&canonical_rows) {
                Ok(selected) => amounts = Some(selected),
                Err(blocker) => blockers.push(blocker.to_owned()),
            }
        }

        let flat_overtime = !itemized
            && amounts
                .as_ref()
                .and_then(|a| a.overtime_pay_won)
                .is_some_and(|won| won > 0);
        if let Some(amounts) = amounts {
            let breakdown = [
                amounts.base_pay_won,
                amounts.overtime_pay_won,
                amounts.meal_allowance_won,
                amounts.taxable_won,
            ];
            match console_payroll_domain::build_line_calculation_for_assessment(
                LineCalculationInput {
                    pay_date: run.pay_date.unwrap_or(run.period_end),
                    gross_won: amounts.gross_won,
                    pension_standard_monthly_income_won: amounts
                        .pension_standard_monthly_income_won,
                    tax_row: amounts.tax_row,
                },
                run.period_end,
            ) {
                Ok(calc) => {
                    let deductions: Vec<Value> = calc
                        .lines
                        .iter()
                        .map(|line| {
                            json!({
                                "code": deduction_code_str(line.code),
                                "label_ko": line.label_ko,
                                "amount_won": line.amount_won,
                                "source_url": match (line.code, annex_url.as_deref()) {
                                    (DeductionCode::IncomeTax, Some(url)) => url,
                                    (DeductionCode::LocalIncomeTax, Some(_)) => console_payroll_domain::local_income_tax_instrument().url,
                                    _ => line.source_url,
                                },
                            })
                        })
                        .collect();
                    let provisional_rate_codes: Vec<&str> = calc
                        .lines
                        .iter()
                        .filter(|line| line.provisional)
                        .map(|line| deduction_code_str(line.code))
                        .collect();
                    insert_line_calculation_in_tx(
                        tx,
                        line_id,
                        version,
                        calc.gross_won,
                        &deductions,
                        calc.total_employee_deductions_won,
                        calc.net_won,
                        &calc.tax_table_version,
                        breakdown,
                        employer,
                        &provisional_rate_codes,
                    )
                    .await?;
                    calculated += 1;
                    sqlx::query(
                        "UPDATE payroll_draft_lines SET calculation_status = 'READY_FOR_REVIEW', \
                         blockers = '[]'::jsonb, updated_at = now() WHERE id = $1",
                    )
                    .bind(line_id)
                    .execute(tx.as_mut())
                    .await?;
                }
                Err(err) => {
                    blockers.push(format!("CALCULATION_REJECTED: {}", err.message));
                    blocked += 1;
                    write_line_blockers(tx, line_id, &blockers).await?;
                }
            }
        } else {
            blocked += 1;
            write_line_blockers(tx, line_id, &blockers).await?;
        }

        // Real attendance-derived signal: overtime hours on the roster line
        // mean the overtime allowance must be confirmed against the gross
        // source. The delta is NOT derivable from a verified source, so it
        // stays NULL.
        if overtime_hours.unwrap_or(0.0) > 0.0 || flat_overtime {
            let inserted = sqlx::query(
                "INSERT INTO payroll_run_exceptions \
                 (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, \
                  amount_delta_won, summary_ko, detail, linked_refs) \
                 SELECT l.org_id, l.run_id, l.id, l.employee_id, l.employee_display_name, \
                        'OVERTIME_ALLOWANCE', 'warn', NULL, $2, $3, $4 \
                 FROM payroll_draft_lines l WHERE l.id = $1 \
                 ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
                 DO UPDATE SET detail=payroll_run_exceptions.detail || excluded.detail,status='OPEN', \
                 resolved_at=NULL,resolved_by=NULL,resolved_reason=NULL,updated_at=now() \
                 WHERE payroll_run_exceptions.detail->>'requires_itemization' IS DISTINCT FROM excluded.detail->>'requires_itemization'",
            )
            .bind(line_id)
            .bind(match overtime_hours.filter(|&hours| hours > 0.0) {
                Some(hours) => format!("{} ({hours:.1} h)", overtime_holds::REVIEW_SUMMARY_KO),
                None => overtime_holds::REVIEW_SUMMARY_KO.to_string(),
            })
            .bind(json!({ "overtime_hours": overtime_hours, "requires_itemization": flat_overtime }))
            .bind(json!([
                { "kind": "payroll_line", "code": display_name, "id": line_id },
                { "kind": "employee", "code": display_name, "id": employee_id },
            ]))
            .execute(tx.as_mut())
            .await?;
            exceptions_created += i64::try_from(inserted.rows_affected()).unwrap_or(0);
        }
    }

    // Modern runs have a unique source label per run. Their series is the pay group and kind.
    // The target run is already locked, including during recalculation.
    let carried = sqlx::query(
        r"WITH previous AS (
            SELECT p.id FROM payroll_draft_runs r JOIN payroll_draft_runs p
              ON p.org_id = r.org_id AND p.period_end < r.period_start
             AND p.pay_group_id IS NOT DISTINCT FROM r.pay_group_id
             AND p.kind IS NOT DISTINCT FROM r.kind
             AND (r.pay_group_id IS NOT NULL OR p.source_label = r.source_label)
            WHERE r.id = $1 ORDER BY p.period_end DESC, p.created_at DESC, p.id DESC LIMIT 1
        )
        INSERT INTO payroll_run_exceptions
            (org_id, run_id, employee_id, employee_display_name, kind, severity,
             amount_delta_won, summary_ko, detail, linked_refs, carried_from_run_id)
        SELECT e.org_id, $1, e.employee_id, e.employee_display_name, e.kind, e.severity,
               e.amount_delta_won, e.summary_ko,
               e.detail || jsonb_build_object('carried_from_exception_id', e.id), e.linked_refs, e.run_id
        FROM payroll_run_exceptions e JOIN previous ON previous.id = e.run_id
        WHERE e.status = 'HELD' AND NOT EXISTS (
            SELECT 1 FROM payroll_run_exceptions x WHERE x.run_id = $1 AND x.carried_from_run_id = e.run_id
              AND (x.detail->>'carried_from_exception_id' = e.id::text
                   OR (NOT x.detail ? 'carried_from_exception_id' AND x.kind = e.kind
                       AND x.employee_id IS NOT DISTINCT FROM e.employee_id))
        )"
    ).bind(run_id).execute(tx.as_mut()).await?;
    exceptions_created += i64::try_from(carried.rows_affected()).unwrap_or(0);

    sqlx::query(
        "UPDATE payroll_draft_runs SET status = 'CALCULATED', updated_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;

    Ok(CalculationOutcome {
        version,
        calculated_lines: calculated,
        blocked_lines: blocked,
        exceptions_created,
    })
}

async fn write_line_blockers(
    tx: &mut Transaction<'_, Postgres>,
    line_id: Uuid,
    blockers: &[String],
) -> Result<(), LifecycleError> {
    sqlx::query(
        "UPDATE payroll_draft_lines SET calculation_status = 'BLOCKED_LEGAL_GATE', \
         blockers = $2, updated_at = now() WHERE id = $1",
    )
    .bind(line_id)
    .bind(serde_json::to_value(blockers).map_err(json_internal)?)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
