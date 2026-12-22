// SPDX-License-Identifier: LicenseRef-Proprietary
//! Per-item deduction columns of the statutory wage ledger, reconciled to the
//! line's stored total so the printed items always add up.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lifecycle::LifecycleError;

/// Deduction columns of one ledger row. `provisional_settlement_won` is the
/// stored settlement line: positive recovers from the employee, negative
/// refunds. `other_deductions_won` holds any code without its own column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerDeductions {
    pub national_pension_won: i64,
    pub health_insurance_won: i64,
    pub long_term_care_won: i64,
    pub employment_insurance_won: i64,
    pub income_tax_won: i64,
    pub local_income_tax_won: i64,
    pub provisional_settlement_won: i64,
    pub other_deductions_won: i64,
}

/// Splits the stored deduction lines into ledger columns. Whatever the named
/// columns do not explain (a code without a column, or a stored total that its
/// lines do not add up to) is shown as other deductions, so the printed items
/// always sum to the stored total and nothing is hidden.
pub fn itemize_ledger_deductions(
    deductions: Option<&Value>,
    total_deductions_won: Option<i64>,
) -> Result<LedgerDeductions, LifecycleError> {
    itemize_lines(
        deductions
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default(),
        total_deductions_won,
    )
}

pub(crate) fn itemize_lines(
    deductions: &[Value],
    total_deductions_won: Option<i64>,
) -> Result<LedgerDeductions, LifecycleError> {
    let mut out = LedgerDeductions::default();
    let mut sum = 0_i128;
    for item in deductions {
        let amount = item
            .get("amount_won")
            .and_then(Value::as_i64)
            .ok_or_else(|| invalid("wage ledger deduction line has no integer amount"))?;
        let slot = match item.get("code").and_then(Value::as_str).unwrap_or_default() {
            "NATIONAL_PENSION" => &mut out.national_pension_won,
            "HEALTH_INSURANCE" => &mut out.health_insurance_won,
            "LONG_TERM_CARE" => &mut out.long_term_care_won,
            "EMPLOYMENT_INSURANCE" => &mut out.employment_insurance_won,
            "INCOME_TAX" => &mut out.income_tax_won,
            "LOCAL_INCOME_TAX" => &mut out.local_income_tax_won,
            "PROVISIONAL_SETTLEMENT" => &mut out.provisional_settlement_won,
            _ => &mut out.other_deductions_won,
        };
        *slot = slot
            .checked_add(amount)
            .ok_or_else(|| invalid("wage ledger deduction overflow"))?;
        sum += i128::from(amount);
    }
    if let Some(total) = total_deductions_won {
        let unexplained = i128::from(total) - sum;
        out.other_deductions_won =
            i64::try_from(i128::from(out.other_deductions_won) + unexplained)
                .map_err(|_| invalid("wage ledger deduction overflow"))?;
    }
    Ok(out)
}

fn invalid(message: &str) -> LifecycleError {
    LifecycleError::InvalidState(message.to_owned())
}
