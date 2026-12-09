// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_domain::{
    GoldenPayrollCase, LineCalculationInput, PayrollReleaseGateInput, ProfessionalReviewerKind,
    ProfessionalValidation, VerifiedNtsTaxRow, validate_release_gate,
};
use serde_json::Value;
use time::Date;
use time::format_description::well_known::Iso8601;

use super::LifecycleError;

/// Parse the release-gate record registered at
/// `payroll_draft_runs.legal_basis.release_gate` and validate it with the
/// domain kernel. An absent or invalid record is a [`LifecycleError::LegalGate`].
pub fn validate_run_release_gate(legal_basis: &Value) -> Result<(), LifecycleError> {
    let Some(gate) = legal_basis.get("release_gate") else {
        return Err(LifecycleError::LegalGate(
            "no release-gate record is registered for this run (labor attorney / tax accountant verification required)"
                .to_owned(),
        ));
    };
    let input = parse_release_gate(gate)?;
    validate_release_gate(&input).map_err(|err| LifecycleError::LegalGate(err.message))
}

fn gate_str(gate: &Value, key: &str) -> Result<String, LifecycleError> {
    gate.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| LifecycleError::LegalGate(format!("release-gate record is missing {key}")))
}

/// The i64 twin of [`gate_str`]. `Value::as_i64` is `None` for a JSON float and
/// for a numeric string, so this refuses `373300.0` and `"373300"` — not merely
/// an absent key.
fn gate_i64(gate: &Value, key: &str) -> Result<i64, LifecycleError> {
    gate.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| LifecycleError::LegalGate(format!("release-gate record is missing {key}")))
}

fn gate_opt_i64(gate: &Value, key: &str) -> Result<Option<i64>, LifecycleError> {
    match gate.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => gate_i64(gate, key).map(Some),
    }
}

fn gate_bool(gate: &Value, key: &str) -> Result<bool, LifecycleError> {
    gate.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| LifecycleError::LegalGate(format!("release-gate record is missing {key}")))
}

pub(super) fn parse_release_gate(gate: &Value) -> Result<PayrollReleaseGateInput, LifecycleError> {
    let rate_table_version = gate_str(gate, "rate_table_version")?;
    let official_source_urls = gate
        .get("official_source_urls")
        .and_then(Value::as_array)
        .map(|urls| {
            urls.iter()
                .map(|url| {
                    url.as_str().map(str::to_owned).ok_or_else(|| {
                        LifecycleError::LegalGate(
                            "release-gate record has a non-string official_source_urls entry"
                                .to_owned(),
                        )
                    })
                })
                .collect::<Result<Vec<_>, LifecycleError>>()
        })
        .transpose()?
        .unwrap_or_default();
    let golden_cases = gate
        .get("golden_cases")
        .and_then(Value::as_array)
        .map(|cases| {
            cases
                .iter()
                .map(|case| {
                    let tax = case.get("nts_tax_row").ok_or_else(|| {
                        LifecycleError::LegalGate(
                            "release-gate record is missing nts_tax_row".to_owned(),
                        )
                    })?;
                    let pension_standard_monthly_income_won =
                        gate_opt_i64(case, "pension_standard_monthly_income_won")?;
                    let taxable_won = gate_opt_i64(case, "taxable_won")?;
                    Ok(GoldenPayrollCase {
                        case_id: gate_str(case, "case_id")?,
                        rate_table_version: gate_str(case, "rate_table_version")?,
                        professionally_validated: gate_bool(case, "professionally_validated")?,
                        inputs: LineCalculationInput {
                            pay_date: Date::parse(&gate_str(case, "pay_date")?, &Iso8601::DEFAULT)
                                .map_err(|err| {
                                    LifecycleError::LegalGate(format!(
                                        "invalid golden case pay_date: {err}"
                                    ))
                                })?,
                            gross_won: gate_i64(case, "monthly_gross_pay_won")?,
                            taxable_won,
                            pension_standard_monthly_income_won,
                            tax_row: VerifiedNtsTaxRow {
                                table_version: gate_str(tax, "table_version")?,
                                monthly_income_tax_won: gate_i64(tax, "monthly_income_tax_won")?,
                                local_income_tax_won: gate_i64(tax, "local_income_tax_won")?,
                            },
                        },
                        expected_total_employee_deductions_won: gate_i64(
                            case,
                            "expected_total_employee_deductions_won",
                        )?,
                    })
                })
                .collect::<Result<Vec<_>, LifecycleError>>()
        })
        .transpose()?
        .unwrap_or_default();
    let professional_validation = gate
        .get("professional_validation")
        .map(|validation| {
            let reviewer_kind = match gate_str(validation, "reviewer_kind")?.as_str() {
                "labor_attorney" => ProfessionalReviewerKind::LaborAttorney,
                "tax_accountant" => ProfessionalReviewerKind::TaxAccountant,
                other => {
                    return Err(LifecycleError::LegalGate(format!(
                        "unknown professional reviewer kind: {other}"
                    )));
                }
            };
            let reviewed_on = Date::parse(&gate_str(validation, "reviewed_on")?, &Iso8601::DEFAULT)
                .map_err(|err| {
                    LifecycleError::LegalGate(format!("invalid reviewed_on date: {err}"))
                })?;
            Ok(ProfessionalValidation {
                reviewer_kind,
                reviewed_on,
                artifact_sha256: gate_str(validation, "artifact_sha256")?,
                reviewer_reference: gate_str(validation, "reviewer_reference")?,
            })
        })
        .transpose()?;
    Ok(PayrollReleaseGateInput {
        rate_table_version,
        official_source_urls,
        golden_cases,
        professional_validation,
    })
}
