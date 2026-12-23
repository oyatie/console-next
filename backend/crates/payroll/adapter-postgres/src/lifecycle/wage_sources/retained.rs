// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{ExpectedRegister, LifecycleError, WageSourceRow};

/// A revision keeps, or restates, every itemization the source it replaces carried.
pub(super) fn check(
    replaced: &serde_json::Value,
    input: &WageSourceRow,
) -> Result<(), LifecycleError> {
    let dropped = |key: &str, kept: bool| replaced.get(key).is_some() && !kept;
    let refusal = if dropped("reconciliation", input.reconciliation.is_some()) {
        "supply the revised overtime itemization when replacing a reconciled source"
    } else if dropped(
        "employer_insurance",
        input.payroll.employer_insurance.is_some(),
    ) {
        "retain or revise the verified employer assessment when replacing this source"
    } else if dropped("earnings", input.payroll.earnings.is_some()) {
        "retain or revise the itemized earnings when replacing this source"
    } else if !ExpectedRegister::retained(replaced, input.payroll.expected_register.as_ref()) {
        "retain or revise the register controls when replacing this source"
    } else {
        return Ok(());
    };
    Err(LifecycleError::Validation(refusal.into()))
}
