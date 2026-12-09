// SPDX-License-Identifier: LicenseRef-Proprietary
//! Typed employer insurance receipt parser and statutory 50/50 employer share
//! derivation for payroll GL journal export.

use std::collections::BTreeSet;

use console_payroll_domain::gl_journal::GlLineInput;
use console_payroll_domain::{
    ContributionCode, StatutoryInsuranceInput, build_statutory_insurance_draft_for_assessment,
};
use serde_json::Value;
use time::Date;

use super::super::wage_ledger::deduction_won;
use crate::lifecycle::LifecycleError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmployerPremiumStatus {
    Verified(i64),
    Unknown(&'static str),
    Invalid(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmployerReceiptStatus {
    Verified {
        employment_stabilization_won: i64,
        workers_compensation_won: i64,
    },
    Unknown(&'static str),
    Invalid(&'static str),
}

fn parse_employer_component(
    receipt: &serde_json::Map<String, Value>,
    key: &str,
) -> EmployerPremiumStatus {
    let Some(component) = receipt.get(key) else {
        return EmployerPremiumStatus::Unknown("COMPONENT_MISSING");
    };
    if component.is_null() {
        return EmployerPremiumStatus::Unknown("COMPONENT_MISSING");
    }
    let Some(obj) = component.as_object() else {
        return EmployerPremiumStatus::Invalid("MALFORMED_EMPLOYER_PREMIUM");
    };
    match obj.get("requires_agency_amount") {
        Some(Value::Bool(true)) => return EmployerPremiumStatus::Unknown("REQUIRES_AGENCY_AMOUNT"),
        Some(Value::Bool(false)) | None | Some(Value::Null) => {}
        Some(_) => return EmployerPremiumStatus::Invalid("MALFORMED_EMPLOYER_PREMIUM"),
    }
    match obj.get("amount_won") {
        None | Some(Value::Null) => EmployerPremiumStatus::Unknown("REQUIRES_AGENCY_AMOUNT"),
        Some(value) => match value.as_i64() {
            Some(amount) if amount >= 0 => EmployerPremiumStatus::Verified(amount),
            _ => EmployerPremiumStatus::Invalid("MALFORMED_EMPLOYER_PREMIUM"),
        },
    }
}

/// Strictly parses `EmployerInsuranceSource::receipt` JSON into verified
/// employer-only premiums or an explicit fail-closed `Unknown` / `Invalid` code.
#[must_use]
pub fn parse_employer_receipt(contributions: Option<&Value>) -> EmployerReceiptStatus {
    let Some(val) = contributions else {
        return EmployerReceiptStatus::Unknown("MISSING_RECEIPT");
    };
    if val.is_null() {
        return EmployerReceiptStatus::Unknown("MISSING_RECEIPT");
    }
    let Some(obj) = val.as_object() else {
        return EmployerReceiptStatus::Invalid("MALFORMED_EMPLOYER_PREMIUM");
    };
    match obj.get("requires_placement_review") {
        Some(Value::Bool(true)) => {
            return EmployerReceiptStatus::Unknown("PLACEMENT_REVIEW_REQUIRED");
        }
        Some(Value::Bool(false)) | None | Some(Value::Null) => {}
        Some(_) => return EmployerReceiptStatus::Invalid("MALFORMED_EMPLOYER_PREMIUM"),
    }
    let employment_stabilization = parse_employer_component(obj, "employment_stabilization");
    let workers_compensation = parse_employer_component(obj, "workers_compensation");
    match (employment_stabilization, workers_compensation) {
        (EmployerPremiumStatus::Verified(es), EmployerPremiumStatus::Verified(wc)) => {
            EmployerReceiptStatus::Verified {
                employment_stabilization_won: es,
                workers_compensation_won: wc,
            }
        }
        (EmployerPremiumStatus::Invalid(code), _) | (_, EmployerPremiumStatus::Invalid(code)) => {
            EmployerReceiptStatus::Invalid(code)
        }
        (EmployerPremiumStatus::Unknown(code), _) | (_, EmployerPremiumStatus::Unknown(code)) => {
            EmployerReceiptStatus::Unknown(code)
        }
    }
}

pub(super) fn collect_employer_receipt_reasons(
    contributions: Option<&Value>,
    reasons: &mut BTreeSet<&'static str>,
) -> Option<(i64, i64)> {
    match parse_employer_receipt(contributions) {
        EmployerReceiptStatus::Verified {
            employment_stabilization_won,
            workers_compensation_won,
        } => Some((employment_stabilization_won, workers_compensation_won)),
        EmployerReceiptStatus::Invalid(code) | EmployerReceiptStatus::Unknown(code) => {
            if let Some(obj) = contributions.and_then(Value::as_object)
                && obj.get("requires_placement_review") != Some(&Value::Bool(true))
            {
                for key in ["employment_stabilization", "workers_compensation"] {
                    match parse_employer_component(obj, key) {
                        EmployerPremiumStatus::Verified(_) => {}
                        EmployerPremiumStatus::Invalid(c) | EmployerPremiumStatus::Unknown(c) => {
                            reasons.insert(c);
                        }
                    }
                }
            }
            reasons.insert(code);
            None
        }
    }
}

fn statutory_employer_health_and_ltc(
    pay_date: Date,
    period_end: Date,
    taxable_won: i64,
    withheld_health_won: i64,
    withheld_ltc_won: i64,
) -> Result<(i64, i64), LifecycleError> {
    let draft = build_statutory_insurance_draft_for_assessment(
        &StatutoryInsuranceInput {
            pay_date,
            monthly_remuneration_won: taxable_won,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: None,
        },
        period_end,
    )
    .map_err(|err| {
        LifecycleError::InvalidState(format!(
            "cannot derive statutory employer insurance shares: {}",
            err.message
        ))
    })?;

    let mut employer_health = None;
    let mut employer_ltc = None;
    for component in &draft.components {
        match component.code {
            ContributionCode::HealthInsurance => {
                if component.employee_won != Some(withheld_health_won) {
                    return Err(LifecycleError::InvalidState(
                        "withheld health insurance does not match statutory calculation".into(),
                    ));
                }
                employer_health = component.employer_won;
            }
            ContributionCode::LongTermCare => {
                if component.employee_won != Some(withheld_ltc_won) {
                    return Err(LifecycleError::InvalidState(
                        "withheld long-term care insurance does not match statutory calculation"
                            .into(),
                    ));
                }
                employer_ltc = component.employer_won;
            }
            _ => {}
        }
    }
    match (employer_health, employer_ltc) {
        (Some(health), Some(ltc)) => Ok((health, ltc)),
        _ => Err(LifecycleError::InvalidState(
            "statutory employer health or long-term care share is unavailable".into(),
        )),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_gl_line_input(
    department: String,
    pay_date: Date,
    period_end: Date,
    gross_won: i64,
    taxable_won: Option<i64>,
    deductions: Option<&Value>,
    net_won: i64,
    employment_stabilization_won: i64,
    workers_compensation_won: i64,
) -> Result<GlLineInput, LifecycleError> {
    let withheld_pension_won = deduction_won(deductions, "NATIONAL_PENSION");
    let withheld_health_won = deduction_won(deductions, "HEALTH_INSURANCE");
    let withheld_ltc_won = deduction_won(deductions, "LONG_TERM_CARE");
    let withheld_employment_won = deduction_won(deductions, "EMPLOYMENT_INSURANCE");
    let insurance_basis_won = taxable_won.unwrap_or(gross_won);
    let (employer_health_won, employer_ltc_won) = statutory_employer_health_and_ltc(
        pay_date,
        period_end,
        insurance_basis_won,
        withheld_health_won,
        withheld_ltc_won,
    )?;
    let employer_employment_won = withheld_employment_won
        .checked_add(employment_stabilization_won)
        .ok_or_else(|| {
            LifecycleError::InvalidState("employer employment insurance overflow".into())
        })?;
    Ok(GlLineInput {
        department,
        gross_won,
        withheld_income_tax_won: deduction_won(deductions, "INCOME_TAX"),
        withheld_local_income_tax_won: deduction_won(deductions, "LOCAL_INCOME_TAX"),
        withheld_pension_won,
        withheld_health_won,
        withheld_ltc_won,
        withheld_employment_won,
        employer_pension_won: withheld_pension_won,
        employer_health_won,
        employer_ltc_won,
        employer_employment_won,
        employer_industrial_accident_won: workers_compensation_won,
        net_won,
    })
}
