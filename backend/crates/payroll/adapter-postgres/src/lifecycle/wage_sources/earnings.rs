// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{LifecycleError, WageFigures};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

/// A missing field permits derivation. Explicit null isn't a valid control total.
pub(super) fn provided<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

impl WageFigures {
    /// Keep the formula inputs and exact derived amounts together on the same
    /// immutable source revision. Use the derived premium for interval checks.
    pub(super) fn resolve(&self) -> Result<(Value, i64, Option<i64>), LifecycleError> {
        if let Some(expected) = &self.expected_register {
            expected.validate()?;
        }
        let mut figures = json!(self);
        let (gross, premium) = if let Some(earnings) = &self.earnings {
            if earnings.has_time_offsets() && self.base_pay_won.is_none() {
                return Err(LifecycleError::Validation(
                    "supply the reviewed base pay after the time adjustment".into(),
                ));
            }
            let totals = earnings
                .calculate()
                .map_err(|error| LifecycleError::Validation(error.message))?;
            for (key, supplied, derived) in [
                (
                    "monthly_gross_pay_won",
                    self.monthly_gross_pay_won,
                    totals.monthly_gross_pay_won,
                ),
                ("base_pay_won", self.base_pay_won, totals.base_pay_won),
                (
                    "overtime_pay_won",
                    self.overtime_pay_won,
                    totals.overtime_pay_won,
                ),
                (
                    "meal_allowance_won",
                    self.meal_allowance_won,
                    totals.meal_allowance_won,
                ),
            ] {
                if supplied.is_some_and(|expected| expected != derived) {
                    return Err(LifecycleError::Refused(
                        console_kernel_core::KernelError::validation(format!(
                            "{key} does not match the earning items"
                        ))
                        .with_code("payroll_earnings_mismatch"),
                    ));
                }
                figures[key] = json!(derived);
            }
            figures["allowance_won"] = json!(totals.allowance_won);
            figures["earnings_version"] = json!(earnings.version());
            (totals.monthly_gross_pay_won, Some(totals.overtime_pay_won))
        } else {
            let gross = self.monthly_gross_pay_won.ok_or_else(|| {
                LifecycleError::Validation("provide monthly gross or itemized earnings".into())
            })?;
            (gross, self.overtime_pay_won)
        };
        if !self.valid(gross) {
            return Err(LifecycleError::Validation(
                "invalid employee payroll source".into(),
            ));
        }
        Ok((figures, gross, premium))
    }
}

/// Recreate the display items from the same locked source as the calculation.
/// Fail closed on a missing version or any discrepancy with the saved figures.
pub(in crate::lifecycle) fn statement(
    source: Option<&Value>,
) -> Result<Option<Vec<console_payroll_domain::earnings::StatementItem>>, LifecycleError> {
    let Some(source) = source else {
        return Ok(None);
    };
    if source.get("earnings").is_none() && source.get("earnings_version").is_none() {
        return Ok(None);
    }
    let invalid =
        || LifecycleError::Validation("the earning source needs a new verified revision".into());
    let earnings: console_payroll_domain::earnings::Earnings =
        serde_json::from_value(source["earnings"].clone()).map_err(|_| invalid())?;
    if source["earnings_version"].as_i64() != Some(earnings.version()) {
        return Err(invalid());
    }
    let (totals, items) = earnings.statement()?;
    for (key, amount) in [
        ("base_pay_won", totals.base_pay_won),
        ("overtime_pay_won", totals.overtime_pay_won),
        ("meal_allowance_won", totals.meal_allowance_won),
        ("allowance_won", totals.allowance_won),
        ("monthly_gross_pay_won", totals.monthly_gross_pay_won),
    ] {
        if source[key].as_i64() != Some(amount) {
            return Err(invalid());
        }
    }
    Ok(Some(items))
}
