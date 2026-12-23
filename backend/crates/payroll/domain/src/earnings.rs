// SPDX-License-Identifier: LicenseRef-Proprietary
//! Itemized earnings and explicitly linked base time adjustments from a reviewed wage source. Rounding is a term
//! of the source. No inferred statutory rates or tax treatment here.
use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
mod offsets;
mod statement;
pub use statement::StatementItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Bucket {
    Base,
    Premium,
    Meal,
    Allowance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Rounding {
    Exact,
    NearestWon,
    UpWon,
    DownWon,
    NearestTen,
    UpTen,
    DownTen,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Earnings {
    pub subtotal_rounding: Rounding,
    pub items: Vec<Item>,
}

/// A fixed amount has one unit at factor 1. An hourly item may use a
/// monthly supplement divided by the employee's agreed hours. Never round
/// that hourly rate before applying the quantity and multiplier.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub code: String,
    /// Only a reviewed time adjustment may subtract from a named base item, at the
    /// item's own rate where it was paid by time.
    #[serde(
        default,
        deserialize_with = "offsets::target",
        skip_serializing_if = "Option::is_none"
    )]
    pub time_offset_for: Option<String>,
    pub bucket: Bucket,
    pub rate_won: u64,
    pub supplement_won: u64,
    pub divisor: u32,
    pub units_micros: u64,
    /// Divide by this only after composing the quantity. For example, enter
    /// the number of minutes as units and 60 here for an hourly rate.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub units_divisor: u32,
    pub factor_bps: u32,
    pub rounding: Rounding,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub base_pay_won: i64,
    pub overtime_pay_won: i64,
    pub meal_allowance_won: i64,
    pub allowance_won: i64,
    pub monthly_gross_pay_won: i64,
}

fn one() -> u32 {
    1
}
fn is_one(value: &u32) -> bool {
    *value == 1
}

const MAX_EXACT: u64 = 9_007_199_254_740_991;
const SCALE: u128 = 1_000_000 * 10_000;

fn range() -> KernelError {
    KernelError::validation("earning calculation exceeds the exact range")
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[derive(Clone, Copy)]
struct Amount(u128, u128);

impl Amount {
    const ZERO: Self = Self(0, 1);

    fn reduced(self) -> Self {
        let common = gcd(self.0, self.1);
        Self(self.0 / common, self.1 / common)
    }

    fn add(&mut self, rhs: Self) -> Result<(), KernelError> {
        let common = gcd(self.1, rhs.1);
        let left = rhs.1 / common;
        let right = self.1 / common;
        let a = self.0.checked_mul(left).ok_or_else(range)?;
        let b = rhs.0.checked_mul(right).ok_or_else(range)?;
        *self = Self(
            a.checked_add(b).ok_or_else(range)?,
            self.1.checked_mul(left).ok_or_else(range)?,
        )
        .reduced();
        Ok(())
    }

    fn round(self, mode: Rounding) -> Result<Self, KernelError> {
        use Rounding::*;
        let step = match mode {
            Exact => return Ok(self),
            NearestWon | UpWon | DownWon => 1,
            NearestTen | UpTen | DownTen => 10,
        };
        let unit = self.1.checked_mul(step).ok_or_else(range)?;
        let remainder = self.0 % unit;
        let increment = match mode {
            NearestWon | NearestTen => remainder >= unit - remainder,
            UpWon | UpTen => remainder > 0,
            _ => false,
        };
        let count = (self.0 / unit)
            .checked_add(u128::from(increment))
            .ok_or_else(range)?;
        Ok(Self(count.checked_mul(step).ok_or_else(range)?, 1))
    }

    fn whole(self, rounding: Rounding) -> Result<i64, KernelError> {
        let value = self.round(rounding)?;
        if value.1 != 1 {
            return Err(KernelError::validation(
                "a fractional earning subtotal needs a rounding rule",
            ));
        }
        i64::try_from(value.0)
            .ok()
            .filter(|&n| n <= 9_007_199_254_740_991)
            .ok_or_else(range)
    }
}

impl Item {
    fn amount(&self) -> Result<Amount, KernelError> {
        if self.rate_won > MAX_EXACT
            || self.supplement_won > MAX_EXACT
            || self.units_micros > MAX_EXACT
            || self.divisor == 0
            || self.units_divisor == 0
            || self.factor_bps == 0
        {
            return Err(KernelError::validation(
                "invalid earning rate, divisor, units or factor",
            ));
        }
        let divisor = u128::from(self.divisor);
        let rate = u128::from(self.rate_won) * divisor + u128::from(self.supplement_won);
        let numerator = rate
            .checked_mul(u128::from(self.units_micros))
            .and_then(|n| n.checked_mul(u128::from(self.factor_bps)))
            .ok_or_else(range)?;
        // Both divisors are u32. Even their product times SCALE fits u128.
        Amount(numerator, divisor * SCALE * u128::from(self.units_divisor))
            .reduced()
            .round(self.rounding)
    }
}

fn valid_code(code: &str) -> bool {
    (1..=64).contains(&code.chars().count())
        && code.trim() == code
        && !code.chars().any(char::is_control)
}

impl Earnings {
    pub fn has_time_offsets(&self) -> bool {
        self.items.iter().any(|item| item.time_offset_for.is_some())
    }

    /// Old source revisions use the implicit unit divisor of one.
    pub fn version(&self) -> i64 {
        if self.has_time_offsets() {
            3
        } else if self.items.iter().any(|item| item.units_divisor != 1) {
            2
        } else {
            1
        }
    }

    pub fn calculate(&self) -> Result<Totals, KernelError> {
        self.compute().map(|(totals, _)| totals)
    }

    fn compute(&self) -> Result<(Totals, Vec<StatementItem>), KernelError> {
        if !(1..=100).contains(&self.items.len()) {
            return Err(KernelError::validation(
                "supply 1 to 100 earning items per employee",
            ));
        }
        offsets::check_rates(&self.items)?;
        let mut ids = BTreeSet::new();
        let adjusted = self.has_time_offsets();
        let mut rows = Vec::new();
        let [mut base, mut premium, mut meal, mut allowance] = [Amount::ZERO; 4];
        for item in &self.items {
            let code = item.code.as_str();
            if !valid_code(code) || !ids.insert(code) {
                return Err(KernelError::validation(
                    "earning codes must be distinct and nonblank",
                ));
            }
            if adjusted && (item.bucket == Bucket::Base || item.time_offset_for.is_some()) {
                rows.push(item.settled_base_item()?);
                continue;
            }
            let subtotal = match item.bucket {
                Bucket::Base => &mut base,
                Bucket::Premium => &mut premium,
                Bucket::Meal => &mut meal,
                Bucket::Allowance => &mut allowance,
            };
            subtotal.add(item.amount()?)?;
        }
        let base_pay_won = if adjusted {
            offsets::settled_base(&rows, self.subtotal_rounding)?
        } else {
            base.whole(self.subtotal_rounding)?
        };
        let overtime_pay_won = premium.whole(self.subtotal_rounding)?;
        let meal_allowance_won = meal.whole(self.subtotal_rounding)?;
        let allowance_won = allowance.whole(self.subtotal_rounding)?;
        // Four exact-range subtotals fit i64. Check the wire range again.
        let gross = base_pay_won + overtime_pay_won + meal_allowance_won + allowance_won;
        if gross > 9_007_199_254_740_991 {
            return Err(range());
        }
        Ok((
            Totals {
                base_pay_won,
                overtime_pay_won,
                meal_allowance_won,
                allowance_won,
                monthly_gross_pay_won: gross,
            },
            rows,
        ))
    }
}

#[cfg(test)]
mod tests;
