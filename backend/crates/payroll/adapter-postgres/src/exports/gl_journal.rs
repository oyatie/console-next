// SPDX-License-Identifier: LicenseRef-Proprietary
//! Double-entry payroll GL journal loader (zero-float balanced export).

#[path = "gl_employer_shares.rs"]
mod employer_shares;

use std::collections::BTreeSet;

use console_payroll_domain::gl_journal::{GlJournalEntry, build_balanced_gl_journal};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

pub use employer_shares::{EmployerPremiumStatus, EmployerReceiptStatus, parse_employer_receipt};
use employer_shares::{build_gl_line_input, collect_employer_receipt_reasons};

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
    let effective_pay_date = pay_date.unwrap_or(period_end);
    let run_status: String = run.try_get("status")?;
    let period_label = attribution_month
        .clone()
        .unwrap_or_else(|| format!("{}-{:02}", period_end.year(), u8::from(period_end.month())));

    let rows = sqlx::query(
        r#"
        SELECT COALESCE(NULLIF(ou.attributes->>'name', ''), NULLIF(e.org_unit, ''), 'UNASSIGNED') AS department,
               c.id AS calc_id,
               c.gross_won, c.taxable_won, c.deductions, c.net_won, c.employer_contributions
        FROM payroll_draft_lines l
        LEFT JOIN payroll_current_line_calculations c
          ON (c.org_id, c.run_id, c.line_id) = (l.org_id, l.run_id, l.id)
        LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id
        LEFT JOIN LATERAL (
            SELECT r.attributes
            FROM org_unit_revisions r
            WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id
            ORDER BY r.version DESC
            LIMIT 1
        ) ou ON e.org_unit_id IS NOT NULL
        WHERE l.run_id = $1 AND l.calculation_status <> 'VOID'
        ORDER BY department, l.id
        "#,
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut uncalculated_count: usize = 0;
    let mut bad_employer_count: usize = 0;
    let mut employer_reasons: BTreeSet<&'static str> = BTreeSet::new();
    let mut verified_employer = Vec::with_capacity(rows.len());

    for row in &rows {
        let calc_id: Option<Uuid> = row.try_get("calc_id")?;
        if calc_id.is_none() {
            uncalculated_count += 1;
            continue;
        }
        let employer: Option<Value> = row.try_get("employer_contributions")?;
        match collect_employer_receipt_reasons(employer.as_ref(), &mut employer_reasons) {
            Some(pair) => verified_employer.push(pair),
            None => bad_employer_count += 1,
        }
    }

    if uncalculated_count > 0 {
        return Err(LifecycleError::InvalidState(format!(
            "cannot export GL journal: {uncalculated_count} active payroll line(s) lack a current calculation"
        )));
    }
    if bad_employer_count > 0 {
        let reasons = employer_reasons.into_iter().collect::<Vec<_>>().join(", ");
        return Err(LifecycleError::InvalidState(format!(
            "cannot export GL journal: {bad_employer_count} payroll line(s) have incomplete or invalid employer insurance assessment ({reasons})"
        )));
    }

    let mut inputs = Vec::with_capacity(rows.len());
    for (row, (employment_stabilization_won, workers_compensation_won)) in
        rows.iter().zip(verified_employer)
    {
        let deductions: Option<Value> = row.try_get("deductions")?;
        inputs.push(build_gl_line_input(
            row.try_get("department")?,
            effective_pay_date,
            period_end,
            row.try_get("gross_won")?,
            row.try_get("taxable_won")?,
            deductions.as_ref(),
            row.try_get("net_won")?,
            employment_stabilization_won,
            workers_compensation_won,
        )?);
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

#[cfg(test)]
mod tests {
    use super::{EmployerReceiptStatus, build_gl_line_input, parse_employer_receipt};
    use console_payroll_domain::gl_journal::build_balanced_gl_journal;
    use console_payroll_domain::{
        ContributionCode, DeductionCode, LineCalculationInput, StatutoryInsuranceInput,
        VerifiedNtsTaxRow, build_line_calculation_for_assessment,
        build_statutory_insurance_draft_for_assessment,
    };
    use serde_json::json;
    use time::macros::date;

    #[test]
    fn parses_employer_receipt_states_and_fails_closed_on_unknown_or_invalid() {
        assert_eq!(
            parse_employer_receipt(None),
            EmployerReceiptStatus::Unknown("MISSING_RECEIPT")
        );
        assert_eq!(
            parse_employer_receipt(Some(&json!(null))),
            EmployerReceiptStatus::Unknown("MISSING_RECEIPT")
        );
        assert_eq!(
            parse_employer_receipt(Some(&json!({
                "requires_placement_review": true,
                "employment_stabilization": null,
                "workers_compensation": null
            }))),
            EmployerReceiptStatus::Unknown("PLACEMENT_REVIEW_REQUIRED")
        );
        assert_eq!(
            parse_employer_receipt(Some(&json!({
                "employment_stabilization": { "method": "EXEMPT", "amount_won": 0, "requires_agency_amount": false }
            }))),
            EmployerReceiptStatus::Unknown("COMPONENT_MISSING")
        );
        assert_eq!(
            parse_employer_receipt(Some(&json!({
                "employment_stabilization": { "method": "PUBLISHED", "amount_won": null, "requires_agency_amount": true },
                "workers_compensation": { "method": "EXEMPT", "amount_won": 0, "requires_agency_amount": false }
            }))),
            EmployerReceiptStatus::Unknown("REQUIRES_AGENCY_AMOUNT")
        );
        assert_eq!(
            parse_employer_receipt(Some(&json!({
                "employment_stabilization": { "method": "AGENCY_AMOUNT", "amount_won": -10, "requires_agency_amount": false },
                "workers_compensation": { "method": "EXEMPT", "amount_won": 0, "requires_agency_amount": false }
            }))),
            EmployerReceiptStatus::Invalid("MALFORMED_EMPLOYER_PREMIUM")
        );
        assert_eq!(
            parse_employer_receipt(Some(&json!({
                "employment_stabilization": { "method": "EXEMPT", "amount_won": 0, "requires_agency_amount": false },
                "workers_compensation": { "method": "AGENCY_AMOUNT", "amount_won": 24_500, "requires_agency_amount": false }
            }))),
            EmployerReceiptStatus::Verified {
                employment_stabilization_won: 0,
                workers_compensation_won: 24_500,
            }
        );
    }

    #[test]
    fn statutory_split_captures_employer_ten_won_residual_and_balances_gl_journal() {
        let pay_date = date!(2026 - 06 - 25);
        let period_end = date!(2026 - 06 - 30);
        // 3,001,000 taxable produces health total 215,770 -> employee 107,880, employer 107,890 (+10 KRW).
        let taxable = 3_001_000_i64;
        let gross = 3_201_000_i64;
        let calc = build_line_calculation_for_assessment(
            LineCalculationInput {
                pay_date,
                gross_won: gross,
                taxable_won: Some(taxable),
                pension_standard_monthly_income_won: None,
                tax_row: VerifiedNtsTaxRow {
                    table_version: "2026-06".into(),
                    monthly_income_tax_won: 74_350,
                    local_income_tax_won: 7_430,
                },
            },
            period_end,
        )
        .unwrap();
        let deductions = json!(
            calc.lines
                .iter()
                .map(|line| json!({
                    "code": match line.code {
                        DeductionCode::NationalPension => "NATIONAL_PENSION",
                        DeductionCode::HealthInsurance => "HEALTH_INSURANCE",
                        DeductionCode::LongTermCare => "LONG_TERM_CARE",
                        DeductionCode::EmploymentInsurance => "EMPLOYMENT_INSURANCE",
                        DeductionCode::IncomeTax => "INCOME_TAX",
                        DeductionCode::LocalIncomeTax => "LOCAL_INCOME_TAX",
                    },
                    "amount_won": line.amount_won,
                }))
                .collect::<Vec<_>>()
        );

        let gl_line = build_gl_line_input(
            "Engineering".into(),
            pay_date,
            period_end,
            gross,
            Some(taxable),
            Some(&deductions),
            calc.net_won,
            7_500,
            21_000,
        )
        .unwrap();

        let draft = build_statutory_insurance_draft_for_assessment(
            &StatutoryInsuranceInput {
                pay_date,
                monthly_remuneration_won: taxable,
                pension_standard_monthly_income_won: None,
                monthly_standard_hours: None,
            },
            period_end,
        )
        .unwrap();
        let health = draft
            .components
            .iter()
            .find(|c| c.code == ContributionCode::HealthInsurance)
            .unwrap();
        let ltc = draft
            .components
            .iter()
            .find(|c| c.code == ContributionCode::LongTermCare)
            .unwrap();

        assert_eq!(gl_line.withheld_health_won, 107_880);
        assert_eq!(gl_line.employer_health_won, 107_890);
        assert_eq!(gl_line.employer_health_won, health.employer_won.unwrap());
        assert_eq!(gl_line.employer_ltc_won, ltc.employer_won.unwrap());
        assert_eq!(gl_line.employer_pension_won, gl_line.withheld_pension_won);
        assert_eq!(
            gl_line.employer_employment_won,
            gl_line.withheld_employment_won + 7_500
        );
        assert_eq!(gl_line.employer_industrial_accident_won, 21_000);

        let journal = build_balanced_gl_journal("2026-06", &[gl_line]).unwrap();
        assert!(journal.balanced);
        assert_eq!(journal.total_debit_won, journal.total_credit_won);
    }

    #[test]
    fn refuses_gl_line_when_withheld_health_mismatches_statutory_draft() {
        let deductions = json!([
            { "code": "NATIONAL_PENSION", "amount_won": 142_500 },
            { "code": "HEALTH_INSURANCE", "amount_won": 1 },
            { "code": "LONG_TERM_CARE", "amount_won": 14_170 },
            { "code": "EMPLOYMENT_INSURANCE", "amount_won": 27_000 },
            { "code": "INCOME_TAX", "amount_won": 74_350 },
            { "code": "LOCAL_INCOME_TAX", "amount_won": 7_430 },
        ]);
        let err = build_gl_line_input(
            "Engineering".into(),
            date!(2026 - 06 - 25),
            date!(2026 - 06 - 30),
            3_000_000,
            Some(3_000_000),
            Some(&deductions),
            2_734_549,
            0,
            0,
        )
        .unwrap_err();
        assert!(err.to_string().contains("health insurance"));
    }
}
