// SPDX-License-Identifier: LicenseRef-Proprietary
//! Pure zero-float retroactive pay diff calculation and run-line folding.

use console_kernel_core::KernelError;

/// Inputs for computing multi-month retroactive pay differences between prior
/// and revised monthly wage components (all exact integer won).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetroDiffInput {
    pub old_base_won: i64,
    pub new_base_won: i64,
    pub old_overtime_won: i64,
    pub new_overtime_won: i64,
    pub old_taxable_allowance_won: i64,
    pub new_taxable_allowance_won: i64,
    pub old_nontaxable_won: i64,
    pub new_nontaxable_won: i64,
    pub months: i64,
}

/// Exact integer won deltas produced by comparing prior and revised pay terms.
/// The four components are disjoint and additive: taxable is base + overtime +
/// other taxable, and gross adds the non-taxable part. No component is a total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RetroDelta {
    pub delta_base_won: i64,
    pub delta_overtime_won: i64,
    pub delta_other_taxable_won: i64,
    pub delta_nontaxable_won: i64,
}

impl RetroDelta {
    /// Taxable delta: `delta_base_won + delta_overtime_won + delta_other_taxable_won`.
    pub fn taxable_won(&self) -> Result<i64, KernelError> {
        self.delta_base_won
            .checked_add(self.delta_overtime_won)
            .and_then(|v| v.checked_add(self.delta_other_taxable_won))
            .ok_or_else(|| KernelError::validation("retroactive taxable delta overflow"))
    }

    /// Total gross won impact (`taxable_won + delta_nontaxable_won`).
    pub fn total_gross_delta_won(&self) -> Result<i64, KernelError> {
        self.taxable_won()?
            .checked_add(self.delta_nontaxable_won)
            .ok_or_else(|| KernelError::validation("retroactive gross delta overflow"))
    }

    /// Ensures the adjustment carries at least one non-zero component and fits
    /// without integer overflow. The components are returned unchanged.
    pub fn validate(&self) -> Result<Self, KernelError> {
        if self.delta_base_won == 0
            && self.delta_overtime_won == 0
            && self.delta_other_taxable_won == 0
            && self.delta_nontaxable_won == 0
        {
            return Err(KernelError::validation(
                "retroactive adjustment must contain at least one non-zero won delta",
            ));
        }
        self.total_gross_delta_won()?;
        Ok(*self)
    }
}

/// Aggregated retroactive pay totals for one employee inside a payroll run.
/// `delta_taxable_won` is the whole taxable delta (base + overtime + other).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RetroTotals {
    pub delta_base_won: i64,
    pub delta_overtime_won: i64,
    pub delta_taxable_won: i64,
    pub delta_nontaxable_won: i64,
    pub total_gross_delta_won: i64,
}

impl RetroTotals {
    #[must_use]
    pub const fn is_zero(&self) -> bool {
        self.delta_base_won == 0
            && self.delta_overtime_won == 0
            && self.delta_taxable_won == 0
            && self.delta_nontaxable_won == 0
            && self.total_gross_delta_won == 0
    }
}

/// Result of folding retroactive adjustments into an employee's run amounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldedRetroAmounts {
    pub gross_won: i64,
    pub taxable_won: Option<i64>,
    pub base_pay_won: Option<i64>,
    pub overtime_pay_won: Option<i64>,
    pub retro_adjustment_won: i64,
}

/// Validates a `YYYY-MM` source attribution period string.
pub fn validate_source_period(raw: &str) -> Result<&str, KernelError> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return Err(KernelError::validation("source_period must be YYYY-MM"));
    }
    let year_ok = bytes[0..4].iter().all(u8::is_ascii_digit);
    let month: u8 = trimmed[5..7]
        .parse()
        .map_err(|_| KernelError::validation("source_period must be YYYY-MM"))?;
    if !year_ok || !(1..=12).contains(&month) {
        return Err(KernelError::validation("source_period must be YYYY-MM"));
    }
    Ok(trimmed)
}

/// Computes exact integer-won retroactive deltas over `months` periods.
pub fn compute_retro_diff(input: RetroDiffInput) -> Result<RetroDelta, KernelError> {
    if input.months <= 0 {
        return Err(KernelError::validation(
            "retroactive months must be positive",
        ));
    }
    let values = [
        input.old_base_won,
        input.new_base_won,
        input.old_overtime_won,
        input.new_overtime_won,
        input.old_taxable_allowance_won,
        input.new_taxable_allowance_won,
        input.old_nontaxable_won,
        input.new_nontaxable_won,
    ];
    if values.iter().any(|v| *v < 0) {
        return Err(KernelError::validation(
            "retroactive wage inputs must be non-negative",
        ));
    }
    let mul = |diff: i64| -> Result<i64, KernelError> {
        let wide = i128::from(diff)
            .checked_mul(i128::from(input.months))
            .ok_or_else(|| KernelError::validation("retroactive delta overflow"))?;
        i64::try_from(wide).map_err(|_| KernelError::validation("retroactive delta overflow"))
    };
    let delta_base_won = mul(input
        .new_base_won
        .checked_sub(input.old_base_won)
        .ok_or_else(|| KernelError::validation("base diff overflow"))?)?;
    let delta_overtime_won = mul(input
        .new_overtime_won
        .checked_sub(input.old_overtime_won)
        .ok_or_else(|| KernelError::validation("overtime diff overflow"))?)?;
    let delta_other_taxable_won = mul(input
        .new_taxable_allowance_won
        .checked_sub(input.old_taxable_allowance_won)
        .ok_or_else(|| KernelError::validation("taxable allowance diff overflow"))?)?;
    let delta_nontaxable_won = mul(input
        .new_nontaxable_won
        .checked_sub(input.old_nontaxable_won)
        .ok_or_else(|| KernelError::validation("nontaxable diff overflow"))?)?;

    RetroDelta {
        delta_base_won,
        delta_overtime_won,
        delta_other_taxable_won,
        delta_nontaxable_won,
    }
    .validate()
}

/// Sums zero or more retroactive adjustments in checked integer arithmetic.
pub fn aggregate_retro_adjustments(items: &[RetroDelta]) -> Result<RetroTotals, KernelError> {
    let mut totals = RetroTotals::default();
    for item in items {
        let normalized = item.validate()?;
        totals.delta_base_won = totals
            .delta_base_won
            .checked_add(normalized.delta_base_won)
            .ok_or_else(|| KernelError::validation("retroactive base sum overflow"))?;
        totals.delta_overtime_won = totals
            .delta_overtime_won
            .checked_add(normalized.delta_overtime_won)
            .ok_or_else(|| KernelError::validation("retroactive overtime sum overflow"))?;
        totals.delta_taxable_won = totals
            .delta_taxable_won
            .checked_add(normalized.taxable_won()?)
            .ok_or_else(|| KernelError::validation("retroactive taxable sum overflow"))?;
        totals.delta_nontaxable_won = totals
            .delta_nontaxable_won
            .checked_add(normalized.delta_nontaxable_won)
            .ok_or_else(|| KernelError::validation("retroactive nontaxable sum overflow"))?;
        totals.total_gross_delta_won = totals
            .delta_taxable_won
            .checked_add(totals.delta_nontaxable_won)
            .ok_or_else(|| KernelError::validation("retroactive gross sum overflow"))?;
    }
    Ok(totals)
}

/// Folds aggregated retroactive adjustments into run line earnings while
/// keeping current-period `base_pay_won` and `overtime_pay_won` strictly
/// separate from `retro_adjustment_won`, maintaining non-negative gross and
/// `0 <= taxable <= gross`.
pub fn fold_retro_into_amounts(
    gross_won: i64,
    taxable_won: Option<i64>,
    base_pay_won: Option<i64>,
    overtime_pay_won: Option<i64>,
    retro: &RetroTotals,
) -> Result<FoldedRetroAmounts, KernelError> {
    if base_pay_won.is_some_and(|v| v < 0) || overtime_pay_won.is_some_and(|v| v < 0) {
        return Err(KernelError::validation(
            "current-period wage breakdown cannot be negative",
        ));
    }
    if retro.is_zero() {
        return Ok(FoldedRetroAmounts {
            gross_won,
            taxable_won,
            base_pay_won,
            overtime_pay_won,
            retro_adjustment_won: 0,
        });
    }
    let next_gross = gross_won
        .checked_add(retro.total_gross_delta_won)
        .ok_or_else(|| KernelError::validation("folded gross wage overflow"))?;
    if next_gross < 0 {
        return Err(KernelError::validation(
            "retroactive adjustment cannot reduce gross pay below zero",
        ));
    }
    let current_taxable = taxable_won.unwrap_or(gross_won);
    let next_taxable = current_taxable
        .checked_add(retro.delta_taxable_won)
        .ok_or_else(|| KernelError::validation("folded taxable wage overflow"))?;
    if next_taxable < 0 || next_taxable > next_gross {
        return Err(KernelError::validation(
            "retroactive adjustment produced out-of-range taxable pay",
        ));
    }

    Ok(FoldedRetroAmounts {
        gross_won: next_gross,
        taxable_won: Some(next_taxable),
        base_pay_won,
        overtime_pay_won,
        retro_adjustment_won: retro.total_gross_delta_won,
    })
}
