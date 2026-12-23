// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{Bucket, Earnings, Rounding, Totals, offsets};
use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};

/// An employee may receive earning codes and amounts but never the input
/// record, source reference, reviewer or comparison register.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatementItem {
    pub bucket: Bucket,
    pub codes: Vec<String>,
    pub amount_won: i64,
    #[serde(
        default,
        deserialize_with = "offsets::target",
        skip_serializing_if = "Option::is_none"
    )]
    pub time_offset_for: Option<String>,
}

impl Earnings {
    pub fn statement(&self) -> Result<(Totals, Vec<StatementItem>), KernelError> {
        let (totals, mut rows) = self.compute()?;
        for (bucket, amount_won) in [
            (Bucket::Base, totals.base_pay_won),
            (Bucket::Premium, totals.overtime_pay_won),
            (Bucket::Meal, totals.meal_allowance_won),
            (Bucket::Allowance, totals.allowance_won),
        ] {
            if bucket == Bucket::Base && !rows.is_empty() {
                continue; // Adjusted base items are settled individually by compute.
            }
            let start = rows.len();
            let mut sum = 0_i128;
            let mut fractional = false;
            let items = self.items.iter().filter(|item| item.bucket == bucket);
            for item in items.clone() {
                let value = item.amount()?;
                if value.1 != 1 {
                    fractional = true;
                    break;
                }
                let amount_won = value.whole(Rounding::Exact)?;
                sum += i128::from(amount_won);
                rows.push(StatementItem {
                    time_offset_for: None,
                    bucket,
                    codes: vec![item.code.clone()],
                    amount_won,
                });
            }
            if fractional || sum != i128::from(amount_won) {
                // Only the bucket was settled in whole won. Do not attribute
                // residual won to a particular item or round the items twice.
                rows.truncate(start);
                rows.push(StatementItem {
                    time_offset_for: None,
                    bucket,
                    codes: items.map(|item| item.code.clone()).collect(),
                    amount_won,
                });
            }
        }
        Ok((totals, rows))
    }
}

impl StatementItem {
    /// The versioned whole-won statement must account for every bucket and
    /// the gross including any separately settled retroactive amount.
    pub fn matches_calculation(
        items: &[Self],
        base: Option<i64>,
        premium: Option<i64>,
        meal: Option<i64>,
        retro: i64,
        gross: i64,
    ) -> bool {
        let (Some(base), Some(premium), Some(meal)) = (base, premium, meal) else {
            return false;
        };
        if !(1..=100).contains(&items.len()) || !(0..=9_007_199_254_740_991).contains(&gross) {
            return false;
        }
        if items.iter().any(|row| row.time_offset_for.is_some())
            && offsets::settled_base(items, Rounding::Exact).ok() != Some(base)
        {
            return false;
        }
        let mut codes = std::collections::BTreeSet::new();
        let (mut b, mut p, mut m, mut total) = (0_i128, 0_i128, 0_i128, 0_i128);
        for row in items {
            if (row.amount_won < 0) != row.time_offset_for.is_some()
                || row.codes.is_empty()
                || row.codes.len() > 100 - codes.len()
            {
                return false;
            }
            for code in &row.codes {
                if !super::valid_code(code) || !codes.insert(code) {
                    return false;
                }
            }
            let amount = i128::from(row.amount_won);
            match row.bucket {
                Bucket::Base => b += amount,
                Bucket::Premium => p += amount,
                Bucket::Meal => m += amount,
                Bucket::Allowance => {}
            }
            total += amount;
        }
        total <= i128::from(super::MAX_EXACT)
            && (b, p, m) == (i128::from(base), i128::from(premium), i128::from(meal))
            && total + i128::from(retro) == i128::from(gross)
    }
}
