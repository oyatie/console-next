// SPDX-License-Identifier: LicenseRef-Proprietary
//! Per-employee provisional difference statement.
//!
//! When a payroll run paid on time using provisional statutory rates (pending
//! promulgation), this module compares each employee's provisional deductions
//! against confirmed deductions once promulgated rates take effect. Positive
//! `delta_won` means the confirmed deduction exceeds the provisional deduction
//! (additional recovery); positive `net_delta_won` means a net refund to the
//! employee in the next run.

use std::collections::BTreeMap;

use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};

/// One deduction item's provisional vs confirmed difference in integer won.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvisionalLineDifference {
    pub code: String,
    pub label_ko: String,
    pub provisional_won: i64,
    pub confirmed_won: i64,
    /// `confirmed_won - provisional_won` (positive = additional deduction to recover).
    pub delta_won: i64,
}

/// Input line pair for one deduction code in a difference statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeductionAmount {
    pub code: String,
    pub label_ko: String,
    pub amount_won: i64,
}

/// Per-employee provisional difference statement for one source payroll period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmployeeProvisionalSettlement {
    pub employee_id: Option<String>,
    pub employee_display_name: String,
    pub source_period: String,
    pub provisional_won: i64,
    pub confirmed_won: i64,
    /// Total deduction delta (`confirmed_won - provisional_won`).
    pub delta_won: i64,
    /// Employee net pay adjustment (`provisional_won - confirmed_won`).
    /// Positive = refund to employee; negative = recovery from employee in next run.
    pub net_delta_won: i64,
    /// What settlements recorded against this period already settled of `net_delta_won`.
    #[serde(default)]
    pub settled_net_won: i64,
    pub lines: Vec<ProvisionalLineDifference>,
}

/// Computes an employee's integer-won difference statement comparing provisional
/// deductions paid on time against confirmed statutory deductions.
pub fn compute_provisional_settlement(
    employee_id: Option<String>,
    employee_display_name: impl Into<String>,
    source_period: impl Into<String>,
    provisional_lines: &[DeductionAmount],
    confirmed_lines: &[DeductionAmount],
) -> Result<EmployeeProvisionalSettlement, KernelError> {
    let mut order: Vec<String> = Vec::new();
    let mut by_code: BTreeMap<String, (String, i64, i64)> = BTreeMap::new();

    for line in provisional_lines {
        if line.amount_won < 0 {
            return Err(KernelError::validation(
                "provisional deduction amount must be non-negative",
            ));
        }
        if !by_code.contains_key(&line.code) {
            order.push(line.code.clone());
        }
        let entry = by_code
            .entry(line.code.clone())
            .or_insert_with(|| (line.label_ko.clone(), 0, 0));
        entry.1 = entry
            .1
            .checked_add(line.amount_won)
            .ok_or_else(|| KernelError::validation("provisional deduction overflow"))?;
    }

    for line in confirmed_lines {
        if line.amount_won < 0 {
            return Err(KernelError::validation(
                "confirmed deduction amount must be non-negative",
            ));
        }
        if !by_code.contains_key(&line.code) {
            order.push(line.code.clone());
        }
        let entry = by_code
            .entry(line.code.clone())
            .or_insert_with(|| (line.label_ko.clone(), 0, 0));
        if entry.0.trim().is_empty() {
            entry.0 = line.label_ko.clone();
        }
        entry.2 = entry
            .2
            .checked_add(line.amount_won)
            .ok_or_else(|| KernelError::validation("confirmed deduction overflow"))?;
    }

    let mut lines = Vec::with_capacity(order.len());
    let mut provisional_won = 0_i64;
    let mut confirmed_won = 0_i64;

    for code in order {
        let Some((label_ko, prov, conf)) = by_code.remove(&code) else {
            continue;
        };
        let delta_won = conf
            .checked_sub(prov)
            .ok_or_else(|| KernelError::validation("settlement line delta overflow"))?;
        provisional_won = provisional_won
            .checked_add(prov)
            .ok_or_else(|| KernelError::validation("provisional total overflow"))?;
        confirmed_won = confirmed_won
            .checked_add(conf)
            .ok_or_else(|| KernelError::validation("confirmed total overflow"))?;
        lines.push(ProvisionalLineDifference {
            code,
            label_ko,
            provisional_won: prov,
            confirmed_won: conf,
            delta_won,
        });
    }

    let delta_won = confirmed_won
        .checked_sub(provisional_won)
        .ok_or_else(|| KernelError::validation("settlement total delta overflow"))?;
    let net_delta_won = provisional_won
        .checked_sub(confirmed_won)
        .ok_or_else(|| KernelError::validation("settlement net delta overflow"))?;

    Ok(EmployeeProvisionalSettlement {
        employee_id,
        employee_display_name: employee_display_name.into(),
        source_period: source_period.into(),
        provisional_won,
        confirmed_won,
        delta_won,
        net_delta_won,
        settled_net_won: 0,
        lines,
    })
}

/// The deduction codes a line paid on `pay_date` and assessed on `assessment_date`
/// computes from a provisional rate or band: the marks every line calculation
/// carries, read from the same statutory components. A mark depends on the rates
/// and bands in force, never on the wage, so the components are built on a zero wage.
pub fn provisional_deduction_codes(
    pay_date: time::Date,
    assessment_date: time::Date,
) -> Result<Vec<&'static str>, KernelError> {
    let draft = crate::build_statutory_insurance_draft_for_assessment(
        &crate::StatutoryInsuranceInput {
            pay_date,
            monthly_remuneration_won: 0,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: None,
        },
        assessment_date,
    )?;
    let mut codes = Vec::new();
    for component in draft.components {
        if !component.employer_only && component.provisional {
            codes.push(crate::deduction_code_for(component.code)?.as_str());
        }
    }
    Ok(codes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn provisional_codes_follow_each_premiums_own_date() {
        // Settled 2026 rates on both dates: nothing is provisional.
        assert!(
            provisional_deduction_codes(date!(2026 - 11 - 25), date!(2026 - 11 - 30))
                .unwrap()
                .is_empty()
        );
        // A December line paid in January: only employment insurance reads the pay date.
        assert_eq!(
            provisional_deduction_codes(date!(2027 - 01 - 10), date!(2026 - 12 - 31)).unwrap(),
            ["EMPLOYMENT_INSURANCE"]
        );
        // Employment insurance on a settled rate while the health band is carried forward:
        // health insurance and the long-term care computed from it stay provisional.
        assert_eq!(
            provisional_deduction_codes(date!(2026 - 12 - 31), date!(2027 - 01 - 31)).unwrap(),
            ["HEALTH_INSURANCE", "LONG_TERM_CARE"]
        );
        assert_eq!(
            provisional_deduction_codes(date!(2027 - 01 - 31), date!(2027 - 01 - 31)).unwrap(),
            ["HEALTH_INSURANCE", "LONG_TERM_CARE", "EMPLOYMENT_INSURANCE"]
        );
    }

    #[test]
    fn the_pending_codes_are_the_codes_a_calculated_line_marks_provisional() {
        let pairs = [
            (date!(2026 - 11 - 25), date!(2026 - 11 - 30)),
            (date!(2027 - 01 - 10), date!(2026 - 12 - 31)),
            (date!(2026 - 12 - 31), date!(2027 - 01 - 31)),
            (date!(2027 - 01 - 31), date!(2027 - 01 - 31)),
        ];
        for (pay_date, assessment_date) in pairs {
            for gross_won in [1_000_000, 3_000_000, 130_000_000] {
                let calc = crate::build_line_calculation_for_assessment(
                    crate::LineCalculationInput {
                        pay_date,
                        gross_won,
                        taxable_won: None,
                        pension_standard_monthly_income_won: None,
                        tax_row: crate::VerifiedNtsTaxRow {
                            table_version: "test".into(),
                            monthly_income_tax_won: 0,
                            local_income_tax_won: 0,
                        },
                    },
                    assessment_date,
                )
                .unwrap();
                let marked: Vec<&str> = calc
                    .lines
                    .iter()
                    .filter(|line| line.provisional)
                    .map(|line| line.code.as_str())
                    .collect();
                assert_eq!(
                    provisional_deduction_codes(pay_date, assessment_date).unwrap(),
                    marked,
                    "{pay_date} / {assessment_date} / {gross_won}"
                );
            }
        }
    }

    fn amt(code: &str, label: &str, amount_won: i64) -> DeductionAmount {
        DeductionAmount {
            code: code.to_owned(),
            label_ko: label.to_owned(),
            amount_won,
        }
    }

    #[test]
    fn computes_recovery_and_refund_per_employee_in_integer_won() {
        let provisional = vec![
            amt("HEALTH_INSURANCE", "Health Insurance", 107_850),
            amt("LONG_TERM_CARE", "Long-Term Care", 14_170),
            amt("EMPLOYMENT_INSURANCE", "Employment Insurance", 27_000),
        ];
        // Confirmed EI rose from 0.9% (27,000) to 1.0% (30,000); LTC dropped by 50 won.
        let confirmed = vec![
            amt("HEALTH_INSURANCE", "Health Insurance", 107_850),
            amt("LONG_TERM_CARE", "Long-Term Care", 14_120),
            amt("EMPLOYMENT_INSURANCE", "Employment Insurance", 30_000),
        ];

        let stmt = compute_provisional_settlement(
            Some("emp-1".to_owned()),
            "Kim Geunro",
            "2027-01",
            &provisional,
            &confirmed,
        )
        .unwrap();

        assert_eq!(stmt.provisional_won, 149_020);
        assert_eq!(stmt.confirmed_won, 151_970);
        assert_eq!(stmt.delta_won, 2_950);
        assert_eq!(stmt.net_delta_won, -2_950);
        assert_eq!(stmt.lines.len(), 3);
        assert_eq!(stmt.lines[0].delta_won, 0);
        assert_eq!(stmt.lines[1].delta_won, -50);
        assert_eq!(stmt.lines[2].delta_won, 3_000);
    }

    #[test]
    fn computes_positive_net_delta_when_confirmed_rate_is_lower() {
        let provisional = vec![amt("LONG_TERM_CARE", "Long-Term Care", 15_000)];
        let confirmed = vec![amt("LONG_TERM_CARE", "Long-Term Care", 14_500)];

        let stmt = compute_provisional_settlement(
            None,
            "Park Geunro",
            "2027-02",
            &provisional,
            &confirmed,
        )
        .unwrap();

        assert_eq!(stmt.provisional_won, 15_000);
        assert_eq!(stmt.confirmed_won, 14_500);
        assert_eq!(stmt.delta_won, -500);
        assert_eq!(stmt.net_delta_won, 500);
    }

    #[test]
    fn rejects_negative_deduction_amounts() {
        let err = compute_provisional_settlement(
            None,
            "Lee Geunro",
            "2027-01",
            &[amt("HEALTH_INSURANCE", "Health Insurance", -10)],
            &[],
        )
        .unwrap_err();
        assert!(err.message.contains("non-negative"));
    }
}
