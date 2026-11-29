// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{LifecycleError, invalid_state, run_head};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WageFigures {
    pub monthly_gross_pay_won: i64,
    pub base_pay_won: Option<i64>,
    pub overtime_pay_won: Option<i64>,
    pub meal_allowance_won: Option<i64>,
    pub taxable_won: Option<i64>,
    pub pension_standard_monthly_income_won: Option<i64>,
    pub nts_tax_row: Withholding,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Withholding {
    pub table_version: String,
    pub monthly_income_tax_won: i64,
    pub local_income_tax_won: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WageSourceRow {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub expected_revision: i32,
    pub source_ref: String,
    pub payroll: WageFigures,
}

impl WageFigures {
    fn valid(&self) -> bool {
        let gross = self.monthly_gross_pay_won;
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
            && (1..=120).contains(&self.nts_tax_row.table_version.trim().chars().count())
            && self.nts_tax_row.monthly_income_tax_won >= 0
            && self.nts_tax_row.local_income_tax_won >= 0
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
    for input in inputs {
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
            || !input.payroll.valid()
        {
            return Err(LifecycleError::Validation(
                "invalid or repeated employee payroll source".into(),
            ));
        }
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM payroll_draft_lines l JOIN employees e ON
             (e.org_id,e.id)=(l.org_id,l.employee_id) WHERE l.run_id=$1 AND l.employee_id=$2
             AND ($3::text IS NULL OR e.employee_number=$3) AND l.calculation_status <> 'VOID'",
        )
        .bind(run_id)
        .bind(employee)
        .bind(number)
        .fetch_one(tx.as_mut())
        .await?;
        if active != 1 {
            return Err(LifecycleError::Validation(
                "employee must identify one active run line".into(),
            ));
        }
        let figures = serde_json::json!(&input.payroll);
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
        if input.expected_revision != current {
            return Err(LifecycleError::InvalidState(
                "payroll source changed; reload its revision".into(),
            ));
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

pub async fn confirm_calculated_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employees: &[Uuid],
) -> Result<(), LifecycleError> {
    let ready: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_draft_lines WHERE run_id=$1 AND employee_id=ANY($2)
         AND calculation_status='READY_FOR_REVIEW'",
    )
    .bind(run_id)
    .bind(employees)
    .fetch_one(tx.as_mut())
    .await?;
    if ready != employees.len() as i64 {
        return Err(LifecycleError::Validation(
            "one or more wage sources failed payroll calculation".into(),
        ));
    }
    Ok(())
}
