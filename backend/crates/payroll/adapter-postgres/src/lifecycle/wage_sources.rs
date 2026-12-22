// SPDX-License-Identifier: LicenseRef-Proprietary
mod earnings;
pub(super) use earnings::stored;
mod register;
mod retained;
use super::{LifecycleError, invalid_state, run_head};
use console_payroll_domain::earned_withholding::{MonthlyWithholdingFacts, earned_withholding};
pub use register::ExpectedRegister;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WageFigures {
    #[serde(default, deserialize_with = "earnings::provided")]
    pub monthly_gross_pay_won: Option<i64>,
    #[serde(
        default,
        deserialize_with = "earnings::provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub earnings: Option<console_payroll_domain::earnings::Earnings>,
    #[serde(
        default,
        deserialize_with = "earnings::provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_register: Option<ExpectedRegister>,
    pub base_pay_won: Option<i64>,
    pub overtime_pay_won: Option<i64>,
    pub meal_allowance_won: Option<i64>,
    pub taxable_won: Option<i64>,
    pub pension_standard_monthly_income_won: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nts_tax_row: Option<Withholding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resident_monthly_annex: Option<MonthlyWithholdingFacts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employer_insurance: Option<super::employer_source::EmployerInsuranceSource>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Withholding {
    pub table_version: String,
    pub monthly_income_tax_won: i64,
    pub local_income_tax_won: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certified_taxable_won: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WageSourceRow {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub expected_revision: i32,
    pub source_ref: String,
    pub payroll: WageFigures,
    pub reconciliation: Option<super::overtime::Reconciliation>,
}

impl WageFigures {
    fn valid(&self, gross: i64) -> bool {
        let components = [
            self.base_pay_won,
            self.overtime_pay_won,
            self.meal_allowance_won,
        ];
        let sum = components
            .into_iter()
            .flatten()
            .try_fold(0_i64, |total, amount| {
                (amount >= 0).then(|| total.checked_add(amount)).flatten()
            });
        sum.is_some_and(|total| total <= gross)
            && self.taxable_won.is_none_or(|n| (0..=gross).contains(&n))
            && self
                .pension_standard_monthly_income_won
                .is_none_or(|n| n >= 0)
            && match (&self.nts_tax_row, self.resident_monthly_annex) {
                (Some(row), None) => {
                    (1..=120).contains(&row.table_version.trim().chars().count())
                        && row.monthly_income_tax_won >= 0
                        && row.local_income_tax_won >= 0
                        && row.certified_taxable_won.is_none_or(|n| n >= 0)
                }
                (None, Some(facts)) => {
                    (0..=self.taxable_won.unwrap_or(gross)).contains(&facts.withholding_wage_won)
                }
                _ => false,
            }
    }
}

/// The same lock serializes source revisions, calculation and run approval.
pub async fn record_wage_sources_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    verifier: Uuid,
    inputs: &[WageSourceRow],
) -> Result<(), LifecycleError> {
    if inputs.is_empty() || inputs.len() > 1000 {
        return Err(LifecycleError::Validation(
            "supply 1–1000 payroll source rows".into(),
        ));
    }
    let run = run_head(tx, run_id, true)
        .await?
        .ok_or(LifecycleError::NotFound)?;
    if !matches!(run.status.as_str(), "ATTENDANCE_CLOSED" | "CALCULATED") {
        return Err(invalid_state("verify wage sources for", &run.status));
    }
    let mut seen = HashSet::new();
    let mut ordered: Vec<_> = inputs.iter().collect();
    ordered.sort_by_key(|input| input.employee_id);
    for input in ordered {
        let employee = input.employee_id;
        let number = input
            .employee_number
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let reference = input.source_ref.trim();
        if !seen.insert(employee)
            || input.expected_revision < 0
            || !(1..=200).contains(&reference.chars().count())
        {
            return Err(LifecycleError::Validation(
                "invalid or repeated employee payroll source".into(),
            ));
        }
        let active: Vec<(Option<Uuid>, Option<Uuid>, String)> = sqlx::query_as(
            "SELECT l.legal_entity_id,l.workplace_id,l.employee_display_name FROM payroll_draft_lines l JOIN employees e ON
             (e.org_id,e.id)=(l.org_id,l.employee_id) WHERE l.run_id=$1 AND l.employee_id=$2
             AND ($3::text IS NULL OR e.employee_number=$3) AND l.calculation_status <> 'VOID'",
        )
        .bind(run_id)
        .bind(employee)
        .bind(number)
        .fetch_all(tx.as_mut())
        .await?;
        let [(entity, workplace, name)] = active.as_slice() else {
            return Err(LifecycleError::Validation(
                "employee must identify one active run line".into(),
            ));
        };
        let (mut figures, gross, premium) = input
            .payroll
            .resolve()
            .map_err(|error| refused_for(employee, name.clone(), error))?;
        let month = run.attribution_month.clone().unwrap_or_else(|| {
            format!(
                "{:04}-{:02}",
                run.period_end.year(),
                u8::from(run.period_end.month())
            )
        });
        if let Some(source) = &input.payroll.employer_insurance {
            figures["employer_contributions"] = source.receipt(&(*entity, *workplace), &month)?;
        }
        if let Some(facts) = input.payroll.resident_monthly_annex {
            // Use the resolved figures, including itemized meal amounts, so
            // initial and retroactive calculations enforce the same bound.
            let basis_gross = figures["monthly_gross_pay_won"]
                .as_i64()
                .ok_or_else(|| LifecycleError::Validation("missing gross pay".into()))?;
            let taxable = super::amounts::taxable_basis(
                basis_gross,
                input.payroll.taxable_won,
                figures["meal_allowance_won"].as_i64(),
            )
            .unwrap_or(basis_gross);
            if !(0..=taxable).contains(&facts.withholding_wage_won) {
                return Err(LifecycleError::Validation(
                    "withholding wage exceeds taxable pay".into(),
                ));
            }
            let date = run.pay_date.unwrap_or(run.period_end);
            let tax = earned_withholding(date, facts)
                .map_err(|e| LifecycleError::Validation(e.to_string()))?;
            let annex = console_payroll_domain::withholding_table_instrument_on(date)
                .map_err(|e| LifecycleError::Validation(e.to_string()))?;
            figures["annex_source_url"] = serde_json::json!(annex.url);
            figures["annex_pay_date"] = serde_json::json!(date.to_string());
            figures["nts_tax_row"] = serde_json::json!(Withholding {
                table_version: tax.table_version,
                monthly_income_tax_won: tax.monthly_income_tax_won,
                local_income_tax_won: tax.local_income_tax_won,
                certified_taxable_won: None,
            });
        }
        if let Some(input) = &input.reconciliation {
            figures["reconciliation"] = serde_json::json!(input);
        }
        let previous: Option<(i32, String, serde_json::Value)> = sqlx::query_as(
            "SELECT revision,source_ref,figures FROM payroll_wage_sources WHERE run_id=$1
             AND employee_id=$2 ORDER BY revision DESC LIMIT 1",
        )
        .bind(run_id)
        .bind(employee)
        .fetch_optional(tx.as_mut())
        .await?;
        let current = previous.as_ref().map_or(0, |row| row.0);
        if previous
            .as_ref()
            .is_some_and(|row| row.1 == reference && row.2 == figures)
        {
            continue;
        }
        if let Some((_, _, replaced)) = &previous {
            retained::check(replaced, input)?;
        }
        if input.expected_revision != current {
            return Err(LifecycleError::InvalidState(
                "payroll source changed; reload its revision".into(),
            ));
        }
        if input.payroll.employer_insurance.is_some() {
            super::employer_source::claim_month(tx, run_id, employee, &month).await?;
        }
        sqlx::query(
            "INSERT INTO payroll_wage_sources
            (org_id,run_id,employee_id,revision,source_ref,figures,verified_by)
            SELECT org_id,id,$2,$3+1,$4,$5,$6 FROM payroll_draft_runs WHERE id=$1",
        )
        .bind(run_id)
        .bind(employee)
        .bind(current)
        .bind(reference)
        .bind(&figures)
        .bind(verifier)
        .execute(tx.as_mut())
        .await?;
        if let Some(reconciliation) = &input.reconciliation {
            super::overtime::write(
                tx,
                run_id,
                employee,
                current + 1,
                run.variable_period_end.unwrap_or(run.period_end),
                gross,
                premium,
                reconciliation,
            )
            .await?;
        }
        sqlx::query("UPDATE payroll_run_exceptions SET status='OPEN',resolved_by=NULL,resolved_at=NULL,resolved_reason=NULL,
           updated_at=now() WHERE run_id=$1 AND employee_id=$2 AND line_id IS NOT NULL AND kind='OVERTIME_ALLOWANCE' AND status IN ('CONFIRMED','HELD')")
          .bind(run_id).bind(employee).execute(tx.as_mut()).await?;
        sqlx::query(
            "UPDATE payroll_draft_lines SET gross_pay_source_present=true,
            nts_tax_row_status='VERIFIED_SOURCE_ROW', updated_at=now()
            WHERE run_id=$1 AND employee_id=$2 AND calculation_status <> 'VOID'",
        )
        .bind(run_id)
        .bind(employee)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

fn refused_for(employee_id: Uuid, name: String, error: LifecycleError) -> LifecycleError {
    match error {
        LifecycleError::Validation(_) | LifecycleError::Refused(_) => {
            LifecycleError::SourceRefused {
                employee_id,
                employee_display_name: name,
                refusal: error.into_kernel_error(),
            }
        }
        other => other,
    }
}

pub async fn confirm_calculated_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employees: &[Uuid],
) -> Result<(), LifecycleError> {
    let blocked: Option<(Uuid, String, sqlx::types::Json<Vec<String>>)> = sqlx::query_as(
        "SELECT employee_id,employee_display_name,blockers FROM payroll_draft_lines WHERE run_id=$1 AND employee_id=ANY($2)
         AND calculation_status NOT IN ('READY_FOR_REVIEW','VOID') ORDER BY employee_id LIMIT 1",
    )
    .bind(run_id)
    .bind(employees)
    .fetch_optional(tx.as_mut())
    .await?;
    if let Some((employee, name, reasons)) = blocked {
        let refusal = register::refusal(&reasons.0.join(", "));
        return Err(refused_for(employee, name, refusal));
    }
    Ok(())
}
