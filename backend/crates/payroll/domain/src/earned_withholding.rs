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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetroWithholdingError {
    StaleStaticTaxRow {
        pre_retro_taxable_won: i64,
        adjusted_taxable_won: i64,
    },
    AnnexLookupFailed(String),
}

impl std::fmt::Display for RetroWithholdingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaleStaticTaxRow {
                pre_retro_taxable_won,
                adjusted_taxable_won,
            } => write!(
                f,
                "static NTS tax row is stale after retroactive taxable change ({pre_retro_taxable_won} -> {adjusted_taxable_won})"
            ),
            Self::AnnexLookupFailed(msg) => write!(f, "Annex 2 withholding lookup failed: {msg}"),
        }
    }
}

impl std::error::Error for RetroWithholdingError {}

/// Revalidates or recomputes NTS withholding when retroactive adjustments alter
/// the taxable basis. Fails closed rather than reusing a stale static tax row.
pub fn resolve_withholding_for_retro(
    pay_date: Date,
    pre_retro_taxable_won: i64,
    folded_taxable_won: i64,
    retro_taxable_delta_won: i64,
    base_tax_row: VerifiedNtsTaxRow,
    annex_facts: Option<MonthlyWithholdingFacts>,
    certified_taxable_won: Option<i64>,
) -> Result<(VerifiedNtsTaxRow, Option<&'static str>), RetroWithholdingError> {
    if retro_taxable_delta_won == 0 {
        return Ok((base_tax_row, None));
    }
    if let Some(mut facts) = annex_facts {
        let Some(adjusted_wage) = facts
            .withholding_wage_won
            .checked_add(retro_taxable_delta_won)
        else {
            return Err(RetroWithholdingError::AnnexLookupFailed(
                "adjusted withholding wage overflow".into(),
            ));
        };
        if adjusted_wage < 0 || adjusted_wage > folded_taxable_won {
            return Err(RetroWithholdingError::AnnexLookupFailed(
                "adjusted withholding wage out of range for folded taxable pay".into(),
            ));
        }
        facts.withholding_wage_won = adjusted_wage;
        let recomputed = earned_withholding(pay_date, facts)
            .map_err(|err| RetroWithholdingError::AnnexLookupFailed(err.message))?;
        let instrument = withholding_table_instrument_on(pay_date)
            .map_err(|err| RetroWithholdingError::AnnexLookupFailed(err.message))?;
        return Ok((recomputed, Some(instrument.url)));
    }
    if certified_taxable_won == Some(folded_taxable_won) {
        return Ok((base_tax_row, None));
    }
    Err(RetroWithholdingError::StaleStaticTaxRow {
        pre_retro_taxable_won,
        adjusted_taxable_won: folded_taxable_won,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        BRACKETS, MonthlyWithholdingFacts, RetroWithholdingError, earned_withholding,
        resolve_withholding_for_retro,
    };
    use crate::{VerifiedNtsTaxRow, withholding_table_instrument_on};
    use time::macros::date;

    fn sample_tax_row() -> VerifiedNtsTaxRow {
        VerifiedNtsTaxRow {
            table_version: "KR-STATIC-2026".into(),
            monthly_income_tax_won: 74_350,
            local_income_tax_won: 7_430,
        }
    }

    fn sample_annex(wage: i64) -> MonthlyWithholdingFacts {
        MonthlyWithholdingFacts {
            withholding_wage_won: wage,
            family_count: 1,
            children_8_to_20: 0,
            election_percent: 100,
            secondary_workplace: false,
            local_discard_sub_ten_won: true,
        }
    }

    #[test]
    fn every_source_row_has_a_nonnegative_extrapolation_difference() {
        for row in BRACKETS {
            assert!(row[10] >= row[11], "monthly wage threshold {}k", row[0]);
        }
    }

    #[test]
    fn zero_or_nontaxable_retro_preserves_base_tax_row() {
        let pay_date = date!(2026 - 06 - 25);
        let base = sample_tax_row();
        let (resolved, url) = resolve_withholding_for_retro(
            pay_date,
            3_000_000,
            3_000_000,
            0,
            base.clone(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(resolved, base);
        assert_eq!(url, None);
    }

    #[test]
    fn taxable_retro_with_annex_recomputes_withholding_and_returns_instrument_url() {
        let pay_date = date!(2026 - 06 - 25);
        let initial_facts = sample_annex(3_000_000);
        let initial_tax = earned_withholding(pay_date, initial_facts).unwrap();
        let expected_facts = sample_annex(3_500_000);
        let expected_tax = earned_withholding(pay_date, expected_facts).unwrap();
        assert_ne!(
            initial_tax.monthly_income_tax_won,
            expected_tax.monthly_income_tax_won
        );

        let (resolved, url) = resolve_withholding_for_retro(
            pay_date,
            3_000_000,
            3_500_000,
            500_000,
            initial_tax,
            Some(initial_facts),
            None,
        )
        .unwrap();
        assert_eq!(resolved, expected_tax);
        assert_eq!(
            url,
            Some(withholding_table_instrument_on(pay_date).unwrap().url)
        );
    }

    #[test]
    fn taxable_retro_with_out_of_range_annex_wage_or_invalid_year_fails_closed() {
        let pay_date = date!(2026 - 06 - 25);
        let err = resolve_withholding_for_retro(
            pay_date,
            3_000_000,
            2_900_000,
            -100_000,
            sample_tax_row(),
            Some(sample_annex(50_000)),
            None,
        )
        .unwrap_err();
        assert!(matches!(err, RetroWithholdingError::AnnexLookupFailed(_)));

        let err_over = resolve_withholding_for_retro(
            pay_date,
            3_000_000,
            3_200_000,
            200_000,
            sample_tax_row(),
            Some(sample_annex(3_100_000)),
            None,
        )
        .unwrap_err();
        assert!(matches!(
            err_over,
            RetroWithholdingError::AnnexLookupFailed(_)
        ));

        let err_year = resolve_withholding_for_retro(
            date!(2028 - 06 - 25),
            3_000_000,
            3_500_000,
            500_000,
            sample_tax_row(),
            Some(sample_annex(3_000_000)),
            None,
        )
        .unwrap_err();
        assert!(matches!(
            err_year,
            RetroWithholdingError::AnnexLookupFailed(_)
        ));
    }

    #[test]
    fn taxable_retro_with_static_row_requires_matching_post_retro_certification() {
        let pay_date = date!(2026 - 06 - 25);
        let base = sample_tax_row();

        let stale_none = resolve_withholding_for_retro(
            pay_date,
            3_000_000,
            3_400_000,
            400_000,
            base.clone(),
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(
            stale_none,
            RetroWithholdingError::StaleStaticTaxRow {
                pre_retro_taxable_won: 3_000_000,
                adjusted_taxable_won: 3_400_000,
            }
        );

        let stale_old_cert = resolve_withholding_for_retro(
            pay_date,
            3_000_000,
            3_400_000,
            400_000,
            base.clone(),
            None,
            Some(3_000_000),
        )
        .unwrap_err();
        assert_eq!(
            stale_old_cert,
            RetroWithholdingError::StaleStaticTaxRow {
                pre_retro_taxable_won: 3_000_000,
                adjusted_taxable_won: 3_400_000,
            }
        );

        let (certified, url) = resolve_withholding_for_retro(
            pay_date,
            3_000_000,
            3_400_000,
            400_000,
            base.clone(),
            None,
            Some(3_400_000),
        )
        .unwrap();
        assert_eq!(certified, base);
        assert_eq!(url, None);
    }
}
