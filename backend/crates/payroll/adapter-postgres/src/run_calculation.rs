// SPDX-License-Identifier: LicenseRef-Proprietary
#[path = "run_calculation_helpers.rs"]
mod helpers;
#[path = "run_calculation_retro.rs"]
mod retro_calc;

use super::*;
use crate::contract_source::{active_contract_terms_in_tx, apply_contract_terms_to_canonical_rows};
use crate::retro::retro_totals_by_employee_in_tx;
use helpers::{overtime_review, raise_run_exceptions_in_tx, record_overtime_exceptions_in_tx};
use retro_calc::compute_line_with_retro;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Default)]
pub struct CalculateRunOptions {
    pub use_taxable_basis: bool,
    pub use_contract_fallback: bool,
}

pub async fn calculate_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<CalculationOutcome, LifecycleError> {
    calculate_run_with_options_in_tx(tx, run_id, CalculateRunOptions::default()).await
}

pub async fn calculate_run_with_options_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    options: CalculateRunOptions,
) -> Result<CalculationOutcome, LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if run.status != "ATTENDANCE_CLOSED" && run.status != "CALCULATED" {
        return Err(invalid_state("calculate", &run.status));
    }
    let changed = crate::roster::take_changed_attendance_in_tx(tx, run.org_id, run_id).await?;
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

    let retro_by_employee = retro_totals_by_employee_in_tx(tx, run_id).await?;
    let lines = helpers::lock_calculation_lines(tx, run_id).await?;

    let employees: Vec<Uuid> = lines
        .iter()
        .filter_map(|row| row.try_get("employee_id").transpose())
        .collect::<Result<_, _>>()?;
    let contracts = if options.use_contract_fallback {
        active_contract_terms_in_tx(tx, &employees, run.period_start, run.period_end).await?
    } else {
        HashMap::new()
    };
    let imported = helpers::imported_pay_in_tx(tx, run_id).await?;
    // Each line is worked out alone and then all are written at once, each kind in one statement.
    let mut calculations = Vec::with_capacity(lines.len());
    let mut held_back: Vec<(Uuid, Value)> = Vec::new();
    let mut reviews = Vec::new();

    for row in &lines {
        let line_id: Uuid = row.try_get("id")?;
        let employee_id: Option<Uuid> = row.try_get("employee_id")?;
        let display_name: String = row.try_get("employee_display_name")?;
        let gross_present: bool = row.try_get("gross_pay_source_present")?;
        let nts_status: String = row.try_get("nts_tax_row_status")?;
        let overtime_tenths: Option<i64> = row.try_get("overtime_tenths")?;
        let overtime_minutes: Option<i64> = row.try_get("overtime_minutes")?;
        let open_minutes: i64 = row.try_get("overtime_open_minutes")?;
        let import_row_ids: Vec<Uuid> = row.try_get("source_data_import_row_ids")?;
        let verified: Option<Value> = row.try_get("wage_source")?;

        let contract_terms = employee_id.and_then(|emp_id| contracts.get(&emp_id));
        let has_contract_base = contract_terms.and_then(|c| c.monthly_base_won).is_some();

        let mut blockers = helpers::attendance_blockers(&changed.unheld, line_id);
        let (register, earning_items) = wage_sources::stored(verified.as_ref(), &mut blockers);
        if !gross_present && verified.is_none() && !has_contract_base {
            blockers.push("GROSS_PAY_SOURCE_MISSING".to_owned());
        }
        if nts_status != "VERIFIED_SOURCE_ROW" {
            blockers.push("NTS_TAX_ROW_UNVERIFIED".to_owned());
        }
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
        // Never "IMPORT": that is the column's default, which readers show as unrecorded
        // because rows written before the column existed, or by an older release, carry it.
        let mut wage_source_kind: &'static str = "IMPORT_LEDGER";
        if blockers.is_empty() {
            let source_result: Result<(Vec<Value>, &'static str), &'static str> =
                if let Some(figures) = verified {
                    Ok((vec![json!({ "payroll": figures })], "WAGE_SOURCE_OVERRIDE"))
                } else {
                    let raw_rows: Vec<Value> = import_row_ids
                        .iter()
                        .filter_map(|id| imported.get(id).cloned())
                        .collect();
                    if options.use_contract_fallback {
                        apply_contract_terms_to_canonical_rows(raw_rows, contract_terms).map(
                            |(enriched, used_contract)| {
                                (
                                    enriched,
                                    if used_contract {
                                        "CONTRACT_TERMS"
                                    } else {
                                        "IMPORT_LEDGER"
                                    },
                                )
                            },
                        )
                    } else {
                        Ok((raw_rows, "IMPORT_LEDGER"))
                    }
                };
            match source_result {
                Ok((canonical_rows, kind)) => {
                    wage_source_kind = kind;
                    match select_source_amounts(&canonical_rows) {
                        Ok(mut selected) => {
                            if options.use_contract_fallback
                                && selected.base_pay_won.is_none()
                                && let Some(contract) = contract_terms
                                && contract.covers_full_period
                                && let Some(base) = contract.monthly_base_won
                                && base
                                    .checked_add(selected.overtime_pay_won.unwrap_or(0))
                                    .and_then(|v| {
                                        v.checked_add(selected.meal_allowance_won.unwrap_or(0))
                                    })
                                    .is_some_and(|total| total <= selected.gross_won)
                            {
                                selected.base_pay_won = Some(base);
                            }
                            amounts = Some(selected);
                        }
                        Err(blocker) => blockers.push(blocker.to_owned()),
                    }
                }
                Err(blocker) => blockers.push(blocker.to_owned()),
            }
        }

        let flat_overtime = !itemized
            && amounts
                .as_ref()
                .and_then(|a| a.overtime_pay_won)
                .is_some_and(|won| won > 0);
        if let Some(amounts) = amounts {
            let mut adjustments = employee_id
                .and_then(|emp_id| retro_by_employee.get(&emp_id))
                .copied()
                .unwrap_or_default();
            // A reviewed register that deducts a pension nobody owes states the wish to pay it.
            let unowed = not_insured::unowed(
                row,
                amounts.pension_standard_monthly_income_won,
                wage_sources::ExpectedRegister::deducts_pension(register.as_ref()),
            )?;
            adjustments.unowed = unowed;
            let meal_allowance_won = amounts.meal_allowance_won;
            let pay_date = run.pay_date.unwrap_or(run.period_end);
            match compute_line_with_retro(
                pay_date,
                run.period_end,
                amounts,
                &adjustments,
                options.use_taxable_basis,
            ) {
                Ok(computed) => {
                    let effective_annex_url = computed.resolved_annex_url.or(annex_url.as_deref());
                    let mut deductions: Vec<Value> = computed
                        .calc
                        .lines
                        .iter()
                        .map(|line| {
                            let mut deduction = json!({
                                "code": line.code.as_str(),
                                "label_ko": line.label_ko,
                                "amount_won": line.amount_won,
                                "source_url": match (line.code, effective_annex_url) {
                                    (DeductionCode::IncomeTax, Some(url)) => url,
                                    (DeductionCode::LocalIncomeTax, Some(_)) => console_payroll_domain::local_income_tax_instrument().url,
                                    _ => line.source_url,
                                },
                            });
                            if let Some(because) = unowed.because(line.code) {
                                deduction["none_because"] = json!(because);
                            }
                            if line.code == DeductionCode::NationalPension {
                                if let Some(wish) = unowed.by_wish {
                                    deduction["by_wish"] = json!(wish);
                                }
                                if let Some(won) = computed.continues_won {
                                    deduction["continues_won"] = json!(won);
                                }
                            }
                            deduction
                        })
                        .collect();
                    let provisional_rate_codes = computed
                        .calc
                        .lines
                        .iter()
                        .filter(|line| line.provisional)
                        .map(|line| line.code.as_str())
                        .collect();
                    if computed.provisional_settlement_won != 0 {
                        deductions.push(json!({
                            "code": "PROVISIONAL_SETTLEMENT",
                            "label_ko": "PROVISIONAL_SETTLEMENT",
                            "amount_won": -computed.provisional_settlement_won,
                            "source_url": "",
                        }));
                    }
                    let checked = register.map_or(Ok(()), |control| {
                        control.verify(
                            computed.calc.gross_won,
                            computed.total_deductions_won,
                            computed.net_won,
                            &deductions,
                        )
                    });
                    if let Err(blocker) = checked {
                        blockers.push(blocker.to_owned());
                    } else {
                        calculations.push(LineCalculation {
                            line_id,
                            gross_won: computed.calc.gross_won,
                            deductions,
                            total_deductions_won: computed.total_deductions_won,
                            net_won: computed.net_won,
                            tax_table_version: computed.calc.tax_table_version,
                            base_pay_won: computed.folded.base_pay_won,
                            overtime_pay_won: computed.folded.overtime_pay_won,
                            meal_allowance_won,
                            taxable_won: computed.folded.taxable_won,
                            employer_contributions: employer,
                            retro_adjustment_won: computed.folded.retro_adjustment_won,
                            wage_source_kind,
                            provisional_rate_codes,
                            insurance_basis_won: computed.insurance_basis_won,
                            pension_standard_monthly_income_won: computed
                                .pension_standard_monthly_income_won,
                            earning_items,
                        });
                    }
                }
                Err(blocker) => blockers.push(blocker),
            }
        }
        if !blockers.is_empty() {
            held_back.push((line_id, json!(blockers)));
        }

        // An overtime cell nobody could read still opens the review, its hours unknown, and
        // hours that fell to none open one that recorded some. So does a register that no longer
        // pays the overtime it had to itemize: until then nobody could answer that one.
        if row.try_get::<bool, _>("overtime_review")? || flat_overtime {
            reviews.push(overtime_review(
                line_id,
                employee_id,
                &display_name,
                overtime_tenths,
                overtime_minutes,
                open_minutes,
                flat_overtime,
            ));
        }
    }

    insert_calculations_in_tx(tx, version, &calculations).await?;
    helpers::write_line_results_in_tx(tx, &calculations, &held_back).await?;
    let mut exceptions_created = record_overtime_exceptions_in_tx(tx, run_id, &reviews).await?;
    exceptions_created += raise_run_exceptions_in_tx(tx, run_id, run.period_end).await?;

    sqlx::query(
        "UPDATE payroll_draft_runs SET status = 'CALCULATED', updated_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;

    Ok(CalculationOutcome {
        version,
        calculated_lines: i64::try_from(calculations.len()).unwrap_or(i64::MAX),
        blocked_lines: i64::try_from(held_back.len()).unwrap_or(i64::MAX),
        exceptions_created,
        attendance: changed,
    })
}
