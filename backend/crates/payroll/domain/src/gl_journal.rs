// SPDX-License-Identifier: LicenseRef-Proprietary
//! Zero-float double-entry payroll GL journal builder.
//!
//! Produces balanced debit/credit entries grouped by department/cost center and
//! statutory account, asserting `sum(debits) == sum(credits)` in `i128` before
//! returning.

use std::collections::BTreeMap;

use console_kernel_core::KernelError;
use serde::Serialize;

/// Exact integer-won input totals for a single employee payroll line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlLineInput {
    pub department: String,
    pub gross_won: i64,
    pub withheld_income_tax_won: i64,
    pub withheld_local_income_tax_won: i64,
    pub withheld_pension_won: i64,
    pub withheld_health_won: i64,
    pub withheld_ltc_won: i64,
    pub withheld_employment_won: i64,
    pub employer_pension_won: i64,
    pub employer_health_won: i64,
    pub employer_ltc_won: i64,
    pub employer_employment_won: i64,
    pub employer_industrial_accident_won: i64,
    pub net_won: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GlJournalEntry {
    pub line_no: usize,
    pub account_code: String,
    pub account_name_ko: String,
    pub account_name_en: String,
    pub cost_center: String,
    pub debit_won: i64,
    pub credit_won: i64,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GlJournalSummary {
    pub entries: Vec<GlJournalEntry>,
    pub total_debit_won: i64,
    pub total_credit_won: i64,
    pub balanced: bool,
}

#[derive(Default)]
struct DeptBucket {
    gross: i128,
    emp_insurance: i128,
    income_tax: i128,
    local_tax: i128,
    pension_payable: i128,
    health_ltc_payable: i128,
    employment_iaci_payable: i128,
    net_payable: i128,
}

/// Builds a double-entry payroll GL journal grouped by cost center and enforces
/// exact `sum(debits) == sum(credits)` balance.
pub fn build_balanced_gl_journal(
    period_label: &str,
    lines: &[GlLineInput],
) -> Result<GlJournalSummary, KernelError> {
    let mut by_dept: BTreeMap<String, DeptBucket> = BTreeMap::new();
    for line in lines {
        let components = [
            line.gross_won,
            line.withheld_income_tax_won,
            line.withheld_local_income_tax_won,
            line.withheld_pension_won,
            line.withheld_health_won,
            line.withheld_ltc_won,
            line.withheld_employment_won,
            line.employer_pension_won,
            line.employer_health_won,
            line.employer_ltc_won,
            line.employer_employment_won,
            line.employer_industrial_accident_won,
            line.net_won,
        ];
        if components.iter().any(|v| *v < 0) {
            return Err(KernelError::validation(
                "GL journal inputs must be non-negative integer won",
            ));
        }
        let employee_deductions = i128::from(line.withheld_income_tax_won)
            + i128::from(line.withheld_local_income_tax_won)
            + i128::from(line.withheld_pension_won)
            + i128::from(line.withheld_health_won)
            + i128::from(line.withheld_ltc_won)
            + i128::from(line.withheld_employment_won);
        if i128::from(line.gross_won) != employee_deductions + i128::from(line.net_won) {
            return Err(KernelError::conflict(
                "payroll line gross does not equal withheld deductions plus net pay",
            ));
        }
        let dept = line.department.trim();
        let cost_center = if dept.is_empty() { "UNASSIGNED" } else { dept }.to_owned();
        let bucket = by_dept.entry(cost_center).or_default();
        let emp_ins = i128::from(line.employer_pension_won)
            + i128::from(line.employer_health_won)
            + i128::from(line.employer_ltc_won)
            + i128::from(line.employer_employment_won)
            + i128::from(line.employer_industrial_accident_won);
        bucket.gross += i128::from(line.gross_won);
        bucket.emp_insurance += emp_ins;
        bucket.income_tax += i128::from(line.withheld_income_tax_won);
        bucket.local_tax += i128::from(line.withheld_local_income_tax_won);
        bucket.pension_payable +=
            i128::from(line.withheld_pension_won) + i128::from(line.employer_pension_won);
        bucket.health_ltc_payable += i128::from(line.withheld_health_won)
            + i128::from(line.withheld_ltc_won)
            + i128::from(line.employer_health_won)
            + i128::from(line.employer_ltc_won);
        bucket.employment_iaci_payable += i128::from(line.withheld_employment_won)
            + i128::from(line.employer_employment_won)
            + i128::from(line.employer_industrial_accident_won);
        bucket.net_payable += i128::from(line.net_won);
    }

    let mut entries = Vec::new();
    let mut total_debit = 0i128;
    let mut total_credit = 0i128;

    let mut push = |code: &str,
                    ko: &str,
                    en: &str,
                    cost_center: &str,
                    debit: i128,
                    credit: i128,
                    desc: String|
     -> Result<(), KernelError> {
        if debit == 0 && credit == 0 {
            return Ok(());
        }
        let debit_won =
            i64::try_from(debit).map_err(|_| KernelError::validation("GL debit overflow"))?;
        let credit_won =
            i64::try_from(credit).map_err(|_| KernelError::validation("GL credit overflow"))?;
        total_debit += debit;
        total_credit += credit;
        entries.push(GlJournalEntry {
            line_no: entries.len() + 1,
            account_code: code.to_owned(),
            account_name_ko: ko.to_owned(),
            account_name_en: en.to_owned(),
            cost_center: cost_center.to_owned(),
            debit_won,
            credit_won,
            description: desc,
        });
        Ok(())
    };

    for (dept, bucket) in &by_dept {
        push(
            "510100",
            "급여",
            "Salary Expense",
            dept,
            bucket.gross,
            0,
            format!("{period_label} {dept} gross salary"),
        )?;
        push(
            "510200",
            "보험료(사업주부담)",
            "Employer Social Insurance Expense",
            dept,
            bucket.emp_insurance,
            0,
            format!("{period_label} {dept} employer statutory insurance"),
        )?;
        push(
            "210100",
            "예수금-소득세",
            "Withheld Income Tax Payable",
            dept,
            0,
            bucket.income_tax,
            format!("{period_label} {dept} withheld income tax"),
        )?;
        push(
            "210110",
            "예수금-지방소득세",
            "Withheld Local Income Tax Payable",
            dept,
            0,
            bucket.local_tax,
            format!("{period_label} {dept} withheld local income tax"),
        )?;
        push(
            "210200",
            "미지급금-국민연금",
            "National Pension Payable",
            dept,
            0,
            bucket.pension_payable,
            format!("{period_label} {dept} national pension payable"),
        )?;
        push(
            "210210",
            "미지급금-건강·장기요양보험",
            "Health & Long-Term Care Payable",
            dept,
            0,
            bucket.health_ltc_payable,
            format!("{period_label} {dept} health and LTC payable"),
        )?;
        push(
            "210220",
            "미지급금-고용·산재보험",
            "Employment & IACI Payable",
            dept,
            0,
            bucket.employment_iaci_payable,
            format!("{period_label} {dept} employment and IACI payable"),
        )?;
        push(
            "210300",
            "미지급급여",
            "Net Wages Payable",
            dept,
            0,
            bucket.net_payable,
            format!("{period_label} {dept} net wages payable"),
        )?;
    }

    if total_debit != total_credit {
        return Err(KernelError::conflict(
            "GL journal is out of balance: debits do not equal credits",
        ));
    }
    let total_debit_won =
        i64::try_from(total_debit).map_err(|_| KernelError::validation("GL total overflow"))?;
    let total_credit_won =
        i64::try_from(total_credit).map_err(|_| KernelError::validation("GL total overflow"))?;

    Ok(GlJournalSummary {
        entries,
        total_debit_won,
        total_credit_won,
        balanced: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_department_journal_balances_exactly_in_integer_won() {
        let lines = vec![
            GlLineInput {
                department: "Engineering".into(),
                gross_won: 5_000_000,
                withheld_income_tax_won: 250_000,
                withheld_local_income_tax_won: 25_000,
                withheld_pension_won: 225_000,
                withheld_health_won: 177_250,
                withheld_ltc_won: 22_950,
                withheld_employment_won: 45_000,
                employer_pension_won: 225_000,
                employer_health_won: 177_250,
                employer_ltc_won: 22_950,
                employer_employment_won: 57_500,
                employer_industrial_accident_won: 35_000,
                net_won: 4_254_800,
            },
            GlLineInput {
                department: "Operations".into(),
                gross_won: 3_000_000,
                withheld_income_tax_won: 80_000,
                withheld_local_income_tax_won: 8_000,
                withheld_pension_won: 135_000,
                withheld_health_won: 106_350,
                withheld_ltc_won: 13_770,
                withheld_employment_won: 27_000,
                employer_pension_won: 135_000,
                employer_health_won: 106_350,
                employer_ltc_won: 13_770,
                employer_employment_won: 34_500,
                employer_industrial_accident_won: 21_000,
                net_won: 2_629_880,
            },
        ];
        let journal = build_balanced_gl_journal("2026-10", &lines).unwrap();
        assert!(journal.balanced);
        assert_eq!(journal.total_debit_won, journal.total_credit_won);
        assert_eq!(journal.total_debit_won, 8_828_320);
        assert_eq!(journal.entries.len(), 16);
    }

    #[test]
    fn refuses_unbalanced_payroll_line_inputs() {
        let bad = GlLineInput {
            department: "Ops".into(),
            gross_won: 3_000_000,
            withheld_income_tax_won: 100_000,
            withheld_local_income_tax_won: 10_000,
            withheld_pension_won: 0,
            withheld_health_won: 0,
            withheld_ltc_won: 0,
            withheld_employment_won: 0,
            employer_pension_won: 0,
            employer_health_won: 0,
            employer_ltc_won: 0,
            employer_employment_won: 0,
            employer_industrial_accident_won: 0,
            net_won: 2_889_999,
        };
        assert!(build_balanced_gl_journal("2026-10", &[bad]).is_err());
    }
}
