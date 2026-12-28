// SPDX-License-Identifier: LicenseRef-Proprietary
//! Per-employee provisional difference statement for a payroll run.

use console_payroll_domain::provisional_settlement::{
    DeductionAmount, EmployeeProvisionalSettlement, compute_provisional_settlement,
    provisional_deduction_codes,
};
use console_payroll_domain::{
    LineCalculation, LineCalculationInput, PremiumShare, VerifiedNtsTaxRow,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, HashMap};
use time::Date;
use uuid::Uuid;

use crate::retro::AFTER_60;
use crate::{PayrollLineDeduction, PgPayrollError};

/// An employee the statement cannot compare, and why: money is never settled
/// on a figure that was not recomputed from the calculation's own inputs.
#[derive(Debug, Clone, Serialize)]
pub struct UnavailableSettlement {
    pub employee_id: Option<Uuid>,
    pub employee_display_name: String,
    /// `CALCULATION_INPUTS_NOT_RECORDED` or `RECOMPUTE_FAILED`.
    pub reason: &'static str,
}

/// Only the social insurance lines carry provisional rates. Income tax comes
/// from its own table, and a settlement line settles an earlier period.
const INSURANCE_CODES: [&str; 4] = [
    "NATIONAL_PENSION",
    "HEALTH_INSURANCE",
    "LONG_TERM_CARE",
    "EMPLOYMENT_INSURANCE",
];

#[derive(Debug, Clone, Serialize)]
pub struct ProvisionalSettlementReport {
    pub run_id: Uuid,
    pub source_period: String,
    pub rates_confirmed: bool,
    pub pending_provisional_rate_codes: Vec<String>,
    pub total_provisional_won: i64,
    pub total_confirmed_won: i64,
    pub total_delta_won: i64,
    pub total_net_delta_won: i64,
    /// What settlements recorded against this run already settled.
    pub total_settled_net_won: i64,
    pub items: Vec<EmployeeProvisionalSettlement>,
    pub unavailable: Vec<UnavailableSettlement>,
}

struct Statements {
    source_period: String,
    pending_codes: Vec<String>,
    items: Vec<EmployeeProvisionalSettlement>,
    unavailable: Vec<UnavailableSettlement>,
}

/// Computes the per-employee provisional difference statement for `run_id`:
/// each line's stored insurance deductions against the same inputs rated with
/// this release's tables, for the premiums the line was marked provisional on.
/// Until a release carries the confirmed rates the two agree and
/// `rates_confirmed` stays false. Each item names what settlements recorded
/// against this run already settled.
pub async fn provisional_settlement_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Option<ProvisionalSettlementReport>, PgPayrollError> {
    let Some(Statements {
        source_period,
        pending_codes,
        mut items,
        unavailable,
    }) = statements_in_tx(tx, run_id, None).await?
    else {
        return Ok(None);
    };
    let settled: HashMap<Uuid, i64> = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT employee_id, SUM(delta_base_won + delta_overtime_won + delta_other_taxable_won \
                + delta_nontaxable_won)::BIGINT \
         FROM payroll_retro_adjustments \
         WHERE source_run_id = $1 AND adjustment_kind = 'PROVISIONAL_SETTLEMENT' GROUP BY employee_id",
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    let (mut total_provisional_won, mut total_confirmed_won, mut total_settled_net_won) =
        (0_i64, 0_i64, 0_i64);
    for item in &mut items {
        item.settled_net_won = item
            .employee_id
            .as_deref()
            .and_then(|id| Uuid::parse_str(id).ok())
            .and_then(|id| settled.get(&id).copied())
            .unwrap_or(0);
        total_provisional_won = total_provisional_won.saturating_add(item.provisional_won);
        total_confirmed_won = total_confirmed_won.saturating_add(item.confirmed_won);
        total_settled_net_won = total_settled_net_won.saturating_add(item.settled_net_won);
    }
    let total_delta_won = total_confirmed_won.saturating_sub(total_provisional_won);
    let total_net_delta_won = total_provisional_won.saturating_sub(total_confirmed_won);
    Ok(Some(ProvisionalSettlementReport {
        run_id,
        source_period,
        rates_confirmed: pending_codes.is_empty(),
        pending_provisional_rate_codes: pending_codes,
        total_provisional_won,
        total_confirmed_won,
        total_delta_won,
        total_net_delta_won,
        total_settled_net_won,
        items,
        unavailable,
    }))
}

/// The person's recorded difference in `run_id`, per premium code, as a net pay
/// change (positive refunds them). Refuses when the line's inputs were not recorded.
pub async fn difference_by_code_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<BTreeMap<String, i64>, PgPayrollError> {
    let Some(statements) = statements_in_tx(tx, run_id, Some(employee_id)).await? else {
        return Ok(BTreeMap::new());
    };
    if !statements.unavailable.is_empty() {
        return Err(console_kernel_core::KernelError::validation(
            "the source run did not record this person's calculation inputs, so its difference cannot be settled",
        )
        .into());
    }
    let mut out = BTreeMap::new();
    for line in statements.items.iter().flat_map(|item| &item.lines) {
        let slot = out.entry(line.code.clone()).or_insert(0_i64);
        *slot = slot.saturating_sub(line.delta_won);
    }
    Ok(out)
}

/// What settlements recorded against `run_id` already settled for the person, per premium code.
/// One recorded on a run still open counts, so it cannot be recorded twice; one whose run went
/// past submission with a calculation that left it out paid nothing and does not count.
pub async fn settled_by_code_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<BTreeMap<String, i64>, PgPayrollError> {
    Ok(sqlx::query_as::<_, (String, i64)>(
        "SELECT c.key, SUM(c.value::bigint)::BIGINT \
         FROM payroll_retro_adjustments r CROSS JOIN LATERAL jsonb_each_text(r.settled_codes) c \
         WHERE r.source_run_id = $1 AND r.employee_id = $2 \
           AND r.adjustment_kind = 'PROVISIONAL_SETTLEMENT' \
           AND NOT EXISTS ( \
             SELECT 1 FROM payroll_draft_runs t \
             WHERE t.org_id = r.org_id AND t.id = r.run_id \
               AND t.status IN ('SUBMITTED', 'APPROVED', 'DISBURSEMENT_SCHEDULED', 'PAID', 'ISSUED') \
               AND NOT EXISTS ( \
                 SELECT 1 FROM payroll_current_line_calculations k \
                 JOIN payroll_draft_lines l ON (l.org_id, l.run_id, l.id) = (k.org_id, k.run_id, k.line_id) \
                 WHERE k.org_id = t.org_id AND k.run_id = t.id AND l.employee_id = r.employee_id \
                   AND k.deductions @> '[{\"code\": \"PROVISIONAL_SETTLEMENT\"}]')) \
         GROUP BY c.key",
    )
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect())
}

async fn statements_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employee: Option<Uuid>,
) -> Result<Option<Statements>, PgPayrollError> {
    let run_row = sqlx::query(
        "SELECT pay_date, period_end, \
                COALESCE(to_char(attribution_month, 'YYYY-MM'), to_char(period_end, 'YYYY-MM')) AS source_period \
         FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(run_row) = run_row else {
        return Ok(None);
    };
    let period_end: Date = run_row.try_get("period_end")?;
    let pay_date: Date = run_row
        .try_get::<Option<Date>, _>("pay_date")?
        .unwrap_or(period_end);
    let source_period: String = run_row.try_get("source_period")?;
    // The marks the run's lines carry: every premium is assessed on the period end.
    let pending_codes: Vec<String> = provisional_deduction_codes(pay_date, period_end)?
        .into_iter()
        .map(str::to_owned)
        .collect();

    let rows = sqlx::query(concat!(
        "SELECT l.employee_id, l.employee_display_name, c.gross_won, \
                c.deductions, c.tax_table_version, \
                c.insurance_basis_won, c.pension_standard_monthly_income_won, \
                c.provisional_rate_codes \
         FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$1"),
        " WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' \
           AND ($2::uuid IS NULL OR l.employee_id = $2) \
         ORDER BY l.employee_company, l.employee_display_name, l.id",
    ))
    .bind(run_id)
    .bind(employee)
    .fetch_all(tx.as_mut())
    .await?;

    let mut items = Vec::with_capacity(rows.len());
    let mut unavailable = Vec::new();
    for row in &rows {
        let employee_id: Option<Uuid> = row.try_get("employee_id")?;
        let display_name: String = row.try_get("employee_display_name")?;
        let gross_won: i64 = row.try_get("gross_won")?;
        let tax_table_version: String = row.try_get("tax_table_version")?;
        let insurance_basis_won: Option<i64> = row.try_get("insurance_basis_won")?;
        let pension: Option<i64> = row.try_get("pension_standard_monthly_income_won")?;
        let raw_deductions: Value = row.try_get("deductions")?;
        let stored: Vec<PayrollLineDeduction> = serde_json::from_value(raw_deductions)
            .map_err(console_platform_db::DbError::Serialize)?;
        // Only the premiums this line was marked provisional on settle: a later
        // change to a confirmed premium is not a settlement.
        let marked: Vec<String> = row.try_get("provisional_rate_codes")?;
        let settles =
            |code: &str| INSURANCE_CODES.contains(&code) && marked.iter().any(|m| m == code);
        let provisional_lines: Vec<DeductionAmount> = stored
            .iter()
            .filter(|d| settles(d.code.as_str()))
            .map(|d| DeductionAmount {
                code: d.code.clone(),
                label_ko: d.label_ko.clone(),
                amount_won: d.amount_won,
            })
            .collect();
        let refuse = |reason| UnavailableSettlement {
            employee_id,
            employee_display_name: display_name.clone(),
            reason,
        };
        let Some(insurance_basis_won) = insurance_basis_won else {
            unavailable.push(refuse("CALCULATION_INPUTS_NOT_RECORDED"));
            continue;
        };
        // Income tax is excluded below, so any valid row stands in for it. Premiums were
        // rated on the pre-retro pay, which a retro recovery leaves above the folded
        // gross; gross only bounds the basis here, so it is taken as at least the basis.
        let recalc = LineCalculation::with_monthly_premiums(
            LineCalculationInput {
                pay_date,
                gross_won: gross_won.max(insurance_basis_won),
                taxable_won: Some(insurance_basis_won),
                pension_standard_monthly_income_won: pension,
                tax_row: VerifiedNtsTaxRow {
                    table_version: tax_table_version,
                    monthly_income_tax_won: 0,
                    local_income_tax_won: 0,
                },
            },
            period_end,
            // A monthly premium the line did not charge is not owed on it now either.
            |code| match stored.iter().find(|d| d.code == code.as_str()) {
                Some(d) if d.amount_won > 0 && d.by_wish.as_deref() == Some(AFTER_60) => {
                    PremiumShare::Whole
                }
                Some(d) if d.amount_won > 0 => PremiumShare::Own,
                _ => PremiumShare::Nothing,
            },
        );
        let Ok(recalc) = recalc else {
            unavailable.push(refuse("RECOMPUTE_FAILED"));
            continue;
        };
        let confirmed_lines: Vec<DeductionAmount> = recalc
            .lines
            .iter()
            .filter(|line| settles(line.code.as_str()))
            .map(|line| DeductionAmount {
                code: line.code.as_str().to_owned(),
                label_ko: line.label_ko.to_owned(),
                amount_won: line.amount_won,
            })
            .collect();
        let settlement = compute_provisional_settlement(
            employee_id.map(|id| id.to_string()),
            display_name,
            source_period.clone(),
            &provisional_lines,
            &confirmed_lines,
        )?;
        items.push(settlement);
    }
    Ok(Some(Statements {
        source_period,
        pending_codes,
        items,
        unavailable,
    }))
}
