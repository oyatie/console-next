// SPDX-License-Identifier: LicenseRef-Proprietary
//! Resident employees' regular monthly earnings under Income Tax Enforcement
//! Decree Article 194 and Annex 2. Certified amounts remain available for other
//! cases, including bonuses, daily employment and individual tax reductions.
use crate::{VerifiedNtsTaxRow, withholding_table_instrument_on};
use console_kernel_core::KernelError;
use time::{Date, macros::date};

/// Monthly lower limit in thousands of won followed by the eleven family columns.
/// The final row is the separate exact ₩10 million anchor for all higher incomes.
static BRACKETS: [[u32; 12]; 647] = include!("../data/annex_brackets_2026.in");

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct MonthlyWithholdingFacts {
    /// Verified Annex 2 monthly earnings after applicable exclusions.
    pub withholding_wage_won: i64,
    /// All eligible family members, including the taxpayer.
    pub family_count: u32,
    pub children_8_to_20: u32,
    pub election_percent: u8,
    pub secondary_workplace: bool,
    /// Local Accounting Act Art. 55 permits a jurisdiction to discard sub-ten-won amounts.
    pub local_discard_sub_ten_won: bool,
}

pub fn earned_withholding(
    pay_date: Date,
    facts: MonthlyWithholdingFacts,
) -> Result<VerifiedNtsTaxRow, KernelError> {
    let instrument = withholding_table_instrument_on(pay_date)?;
    if !matches!(pay_date.year(), 2026 | 2027)
        || facts.withholding_wage_won < 0
        || facts.family_count == 0
        || facts.children_8_to_20 >= facts.family_count
        || !matches!(facts.election_percent, 80 | 100 | 120)
    {
        return Err(KernelError::validation("invalid monthly Annex 2 facts"));
    }
    let (family, children) = if facts.secondary_workplace {
        (1, 0)
    } else {
        (facts.family_count, facts.children_8_to_20)
    };
    let wages = facts.withholding_wage_won;
    let k = wages / 1_000;
    let idx = BRACKETS.partition_point(|row| i64::from(row[0]) <= k);
    let tax = if idx == 0 {
        0
    } else {
        let row = &BRACKETS[idx - 1];
        // Annex note 4 extrapolates the difference between the last two columns.
        let extrapolation =
            i128::from(family.saturating_sub(11)) * (i128::from(row[10]) - i128::from(row[11]));
        let base = i128::from(row[family.min(11) as usize]) - extrapolation;
        // Keep the published upper-bracket formula at full precision through the election.
        let scaled = base * 10_000 + high_wage_tax(wages);
        let credit = i128::from(child_credit(pay_date, children)) * 10_000;
        let elected = (scaled - credit).max(0) * i128::from(facts.election_percent);
        i64::try_from(elected / 10_000_000 * 10)
            .map_err(|_| KernelError::validation("monthly withholding amount overflow"))?
    };
    // Income Tax Act Art. 86(1), Treasury Funds Management Act Art. 47.
    let national = if tax < 1_000 { 0 } else { tax };
    let local = national / 10;
    let local = if facts.local_discard_sub_ten_won {
        local / 10 * 10
    } else {
        local
    };
    Ok(VerifiedNtsTaxRow {
        table_version: format!("KR-ANNEX2-{}", instrument.enforced_on),
        monthly_income_tax_won: national,
        local_income_tax_won: local,
    })
}

fn child_credit(pay_date: Date, children: u32) -> i64 {
    // Presidential Decree 36129, supplementary Article 15.
    let (first, two, extra) = if pay_date < date!(2026 - 03 - 01) {
        (12_500, 29_160, 25_000)
    } else {
        (20_830, 45_830, 33_330)
    };
    match children {
        0 => 0,
        1 => first,
        _ => two + i64::from(children - 2) * extra,
    }
}

/// Extra tax above the exact ₩10 million row, scaled by 10,000.
fn high_wage_tax(wages: i64) -> i128 {
    let (start, flat, marginal) = match wages {
        ..=10_000_000 => return 0,
        10_000_001..=14_000_000 => (10_000_000, 25_000, 98 * 35),
        14_000_001..=28_000_000 => (14_000_000, 1_397_000, 98 * 38),
        28_000_001..=30_000_000 => (28_000_000, 6_610_600, 98 * 40),
        30_000_001..=45_000_000 => (30_000_000, 7_394_600, 100 * 40),
        45_000_001..=87_000_000 => (45_000_000, 13_394_600, 100 * 42),
        _ => (87_000_000, 31_034_600, 100 * 45),
    };
    i128::from(flat) * 10_000 + i128::from(wages - start) * i128::from(marginal)
}

#[cfg(test)]
mod tests {
    use super::BRACKETS;

    #[test]
    fn every_source_row_has_a_nonnegative_extrapolation_difference() {
        for row in BRACKETS {
            assert!(row[10] >= row[11], "monthly wage threshold {}k", row[0]);
        }
    }
}
