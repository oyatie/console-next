// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{Bucket, Earnings, Rounding, Totals};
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
}

impl Earnings {
    pub fn statement(&self) -> Result<(Totals, Vec<StatementItem>), KernelError> {
        let totals = self.calculate()?;
        let mut rows = Vec::new();
        for (bucket, amount_won) in [
            (Bucket::Base, totals.base_pay_won),
            (Bucket::Premium, totals.overtime_pay_won),
            (Bucket::Meal, totals.meal_allowance_won),
            (Bucket::Allowance, totals.allowance_won),
        ] {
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
                    bucket,
                    codes: items.map(|item| item.code.clone()).collect(),
                    amount_won,
                });
            }
        }
        Ok((totals, rows))
    }
}
