// SPDX-License-Identifier: LicenseRef-Proprietary
//! Double-entry payroll GL journal loader (zero-float balanced export).

use console_payroll_domain::gl_journal::{GlJournalEntry, GlLineInput, build_balanced_gl_journal};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::wage_ledger::deduction_won;
use crate::lifecycle::LifecycleError;

#[derive(Debug, Clone, Serialize)]
pub struct PayrollGlJournalReport {
    pub run_id: Uuid,
    pub attribution_month: Option<String>,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: Option<String>,
    pub run_status: String,
    pub currency: &'static str,
    pub line_count: usize,
    pub total_debit_won: i64,
    pub total_credit_won: i64,
    pub balanced: bool,
    pub entries: Vec<GlJournalEntry>,
}

fn employer_share_won(contributions: Option<&Value>, keys: &[&str]) -> i64 {
    let Some(val) = contributions else {
        return 0;
    };
    if let Some(items) = val.get("items").and_then(Value::as_array) {
        for item in items {
            let code = item.get("code").and_then(Value::as_str).unwrap_or_default();
            if keys.contains(&code)
                && let Some(won) = item.get("amount_won").and_then(Value::as_i64)
            {
                return won.max(0);
            }
        }
    }
    for key in keys {
        if let Some(won) = val.get(*key).and_then(Value::as_i64) {
            return won.max(0);
        }
    }
    0
}

pub async fn load_gl_journal_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<PayrollGlJournalReport, LifecycleError> {
    let run = sqlx::query(
        r#"
        SELECT id, to_char(attribution_month, 'YYYY-MM') AS attribution_month,
               period_start, period_end, pay_date, status
        FROM payroll_draft_runs
        WHERE id = $1
        "#,
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or(LifecycleError::NotFound)?;

    let attribution_month: Option<String> = run.try_get("attribution_month")?;
    let period_start: Date = run.try_get("period_start")?;
    let period_end: Date = run.try_get("period_end")?;
    let pay_date: Option<Date> = run.try_get("pay_date")?;
    let run_status: String = run.try_get("status")?;
    let period_label = attribution_month
        .clone()
        .unwrap_or_else(|| format!("{}-{:02}", period_end.year(), u8::from(period_end.month())));

    let rows = sqlx::query(
        r#"
        SELECT COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, ''), 'UNASSIGNED') AS department,
               c.gross_won, c.deductions, c.net_won, c.employer_contributions
        FROM payroll_current_line_calculations c
        JOIN payroll_draft_lines l
          ON (l.org_id, l.run_id, l.id) = (c.org_id, c.run_id, c.line_id)
        LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id
        LEFT JOIN LATERAL (
            SELECT r.attributes
            FROM org_unit_revisions r
            WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id
            ORDER BY r.version DESC
            LIMIT 1
        ) ou ON e.org_unit_id IS NOT NULL
        WHERE c.run_id = $1 AND l.calculation_status <> 'VOID'
        ORDER BY department, l.id
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut inputs = Vec::with_capacity(rows.len());
    for row in &rows {
        let deductions: Option<Value> = row.try_get("deductions")?;
        let employer: Option<Value> = row.try_get("employer_contributions")?;
        inputs.push(GlLineInput {
            department: row.try_get("department")?,
            gross_won: row.try_get("gross_won")?,
            withheld_income_tax_won: deduction_won(deductions.as_ref(), "INCOME_TAX"),
            withheld_local_income_tax_won: deduction_won(deductions.as_ref(), "LOCAL_INCOME_TAX"),
            withheld_pension_won: deduction_won(deductions.as_ref(), "NATIONAL_PENSION"),
            withheld_health_won: deduction_won(deductions.as_ref(), "HEALTH_INSURANCE"),
            withheld_ltc_won: deduction_won(deductions.as_ref(), "LONG_TERM_CARE"),
            withheld_employment_won: deduction_won(deductions.as_ref(), "EMPLOYMENT_INSURANCE"),
            employer_pension_won: employer_share_won(
                employer.as_ref(),
                &["NATIONAL_PENSION", "national_pension_won"],
            ),
            employer_health_won: employer_share_won(
                employer.as_ref(),
                &["HEALTH_INSURANCE", "health_insurance_won"],
            ),
            employer_ltc_won: employer_share_won(
                employer.as_ref(),
                &["LONG_TERM_CARE", "long_term_care_won"],
            ),
            employer_employment_won: employer_share_won(
                employer.as_ref(),
                &["EMPLOYMENT_INSURANCE", "employment_insurance_won"],
            ),
            employer_industrial_accident_won: employer_share_won(
                employer.as_ref(),
                &["INDUSTRIAL_ACCIDENT", "industrial_accident_won"],
            ),
            net_won: row.try_get("net_won")?,
        });
    }

    let journal = build_balanced_gl_journal(&period_label, &inputs)
        .map_err(|err| LifecycleError::InvalidState(err.message))?;

    Ok(PayrollGlJournalReport {
        run_id,
        attribution_month,
        period_start: period_start.to_string(),
        period_end: period_end.to_string(),
        pay_date: pay_date.map(|d| d.to_string()),
        run_status,
        currency: "KRW",
        line_count: rows.len(),
        total_debit_won: journal.total_debit_won,
        total_credit_won: journal.total_credit_won,
        balanced: journal.balanced,
        entries: journal.entries,
    })
}
