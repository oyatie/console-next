// SPDX-License-Identifier: LicenseRef-Proprietary
//! A time adjustment reduces only its named, individually settled base item.
//! Never spread a reduction across unrelated items or infer a deduction.
use super::{Amount, Bucket, Item, MAX_EXACT, Rounding, StatementItem, range};
use console_kernel_core::KernelError;
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

// Only absence means an ordinary earning. Reject an explicitly null target.
pub(super) fn target<'de, D: Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    String::deserialize(input).map(Some)
}

fn invalid() -> KernelError {
    KernelError::validation(
        "time adjustments need a distinct covered base item and whole-won amounts",
    )
}

impl Item {
    /// More than one unit is counted time. One unit, or a part of one, is a salary or its
    /// prorated share, and only that converts to an hourly rate of its own.
    fn paid_by_time(&self) -> bool {
        self.units_micros > 1_000_000 * u64::from(self.units_divisor)
    }

    fn rate(&self) -> (u64, u64, u32) {
        (self.rate_won, self.supplement_won, self.divisor)
    }

    pub(super) fn settled_base_item(&self) -> Result<StatementItem, KernelError> {
        let adjustment = self.time_offset_for.is_some();
        if self.bucket != Bucket::Base || (adjustment && self.factor_bps != 10_000) {
            return Err(invalid());
        }
        // Apply the source's item rule to the magnitude before subtraction.
        let value = self.amount()?.whole(Rounding::Exact)?;
        Ok(StatementItem {
            bucket: self.bucket,
            codes: vec![self.code.clone()],
            amount_won: if adjustment { -value } else { value },
            time_offset_for: self.time_offset_for.clone(),
        })
    }
}

/// Time paid at one rate is never taken back at another.
pub(super) fn check_rates(items: &[Item]) -> Result<(), KernelError> {
    for time in items {
        let Some(target) = &time.time_offset_for else {
            continue;
        };
        if items
            .iter()
            .any(|paid| paid.code == *target && paid.paid_by_time() && paid.rate() != time.rate())
        {
            return Err(KernelError::validation(format!(
                "time adjustment {} must use the rate, supplement and divisor of {target}",
                time.code
            ))
            .with_code("payroll_time_rate_mismatch")
            .with_field(&time.code));
        }
    }
    Ok(())
}

/// Shared by calculation, issuance and annual review. Entries can be in any
/// order. Every adjustment must be covered by its own original base item,
/// even if other earnings would leave the employee with positive gross.
pub(super) fn settled_base(
    items: &[StatementItem],
    rounding: Rounding,
) -> Result<i64, KernelError> {
    let mut remaining = BTreeMap::new();
    let mut positive = 0_i64;
    for item in items {
        if item.bucket != Bucket::Base {
            if item.time_offset_for.is_some() {
                return Err(invalid());
            }
            continue;
        }
        let [code] = item.codes.as_slice() else {
            return Err(invalid());
        };
        if item.time_offset_for.is_none() {
            let amount = item.amount_won;
            if amount < 0 || remaining.insert(code.as_str(), amount).is_some() {
                return Err(invalid());
            }
            positive = positive.checked_add(amount).ok_or_else(range)?;
        }
    }
    if positive.unsigned_abs() > MAX_EXACT {
        return Err(range());
    }
    for item in items {
        if let Some(target) = &item.time_offset_for {
            let balance = remaining.get_mut(target.as_str()).ok_or_else(invalid)?;
            if item.amount_won >= 0 || item.amount_won < -*balance {
                return Err(invalid());
            }
            *balance += item.amount_won;
        }
    }
    let net: i64 = remaining.values().sum();
    // Never hide a time adjustment in a grouped statement row or allocate
    // any residual won to an employee's time.
    if Amount(u128::from(net.unsigned_abs()), 1).whole(rounding)? != net {
        return Err(invalid());
    }
    Ok(net)
}
