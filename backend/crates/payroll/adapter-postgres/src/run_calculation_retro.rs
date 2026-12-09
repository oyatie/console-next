// SPDX-License-Identifier: LicenseRef-Proprietary
//! Pure line-calculation composition folding retroactive adjustments and
//! revalidating or recomputing NTS withholding before statutory insurance math.

use console_payroll_domain::earned_withholding::{
    RetroWithholdingError, resolve_withholding_for_retro,
};
use console_payroll_domain::retro::{FoldedRetroAmounts, RetroTotals, fold_retro_into_amounts};
use console_payroll_domain::{LineCalculation, build_line_calculation_for_assessment};
use time::Date;

use super::super::{LineCalculationInput, SourceAmounts};

pub(super) struct ComputedLine {
    pub(super) folded: FoldedRetroAmounts,
    pub(super) calc: LineCalculation,
    pub(super) resolved_annex_url: Option<&'static str>,
}

pub(super) fn compute_line_with_retro(
    pay_date: Date,
    period_end: Date,
    amounts: SourceAmounts,
    retro: &RetroTotals,
) -> Result<ComputedLine, String> {
    let pre_retro_taxable_won = amounts.taxable_won.unwrap_or(amounts.gross_won);
    let folded = fold_retro_into_amounts(
        amounts.gross_won,
        amounts.taxable_won,
        amounts.base_pay_won,
        amounts.overtime_pay_won,
        retro,
    )
    .map_err(|err| format!("CALCULATION_REJECTED: {}", err.message))?;
    let folded_taxable_won = folded.taxable_won.unwrap_or(folded.gross_won);
    let (resolved_tax_row, resolved_annex_url) = resolve_withholding_for_retro(
        pay_date,
        pre_retro_taxable_won,
        folded_taxable_won,
        retro.delta_taxable_won,
        amounts.tax_row,
        amounts.resident_monthly_annex,
        amounts.certified_taxable_won,
    )
    .map_err(|err| match err {
        RetroWithholdingError::StaleStaticTaxRow { .. } => {
            "NTS_TAX_ROW_STALE_AFTER_RETRO".to_owned()
        }
        RetroWithholdingError::AnnexLookupFailed(msg) => {
            format!("NTS_WITHHOLDING_LOOKUP_FAILED: {msg}")
        }
    })?;
    let calc = build_line_calculation_for_assessment(
        LineCalculationInput {
            pay_date,
            gross_won: folded.gross_won,
            taxable_won: folded.taxable_won,
            pension_standard_monthly_income_won: amounts.pension_standard_monthly_income_won,
            tax_row: resolved_tax_row,
        },
        period_end,
    )
    .map_err(|err| format!("CALCULATION_REJECTED: {}", err.message))?;
    Ok(ComputedLine {
        folded,
        calc,
        resolved_annex_url,
    })
}

#[cfg(test)]
mod tests {
    use super::super::super::SourceAmounts;
    use super::compute_line_with_retro;
    use console_payroll_domain::earned_withholding::{MonthlyWithholdingFacts, earned_withholding};
    use console_payroll_domain::retro::RetroTotals;
    use console_payroll_domain::{DeductionCode, VerifiedNtsTaxRow};
    use time::macros::date;

    fn base_amounts(
        annex: Option<MonthlyWithholdingFacts>,
        certified: Option<i64>,
    ) -> SourceAmounts {
        SourceAmounts {
            gross_won: 3_200_000,
            base_pay_won: Some(3_000_000),
            overtime_pay_won: Some(0),
            meal_allowance_won: Some(200_000),
            taxable_won: Some(3_000_000),
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "STATIC-2026".into(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
            },
            resident_monthly_annex: annex,
            certified_taxable_won: certified,
        }
    }

    #[test]
    fn taxable_retro_blocks_stale_static_row_and_recomputes_annex_or_accepts_certified() {
        let pay_date = date!(2026 - 06 - 25);
        let period_end = date!(2026 - 06 - 30);
        let taxable_retro = RetroTotals {
            delta_base_won: 500_000,
            delta_overtime_won: 0,
            delta_taxable_won: 500_000,
            delta_nontaxable_won: 0,
            total_gross_delta_won: 500_000,
        };

        let stale = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &taxable_retro,
        );
        assert_eq!(
            stale.err().as_deref(),
            Some("NTS_TAX_ROW_STALE_AFTER_RETRO")
        );

        let facts = MonthlyWithholdingFacts {
            withholding_wage_won: 3_000_000,
            family_count: 1,
            children_8_to_20: 0,
            election_percent: 100,
            secondary_workplace: false,
            local_discard_sub_ten_won: true,
        };
        let recomputed = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(Some(facts), None),
            &taxable_retro,
        )
        .unwrap();
        let expected_tax = earned_withholding(
            pay_date,
            MonthlyWithholdingFacts {
                withholding_wage_won: 3_500_000,
                ..facts
            },
        )
        .unwrap();
        let income_tax = recomputed
            .calc
            .lines
            .iter()
            .find(|line| line.code == DeductionCode::IncomeTax)
            .unwrap()
            .amount_won;
        assert_eq!(income_tax, expected_tax.monthly_income_tax_won);
        assert!(recomputed.resolved_annex_url.is_some());
        assert_eq!(recomputed.folded.base_pay_won, Some(3_000_000));
        assert_eq!(recomputed.folded.retro_adjustment_won, 500_000);

        let certified = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, Some(3_500_000)),
            &taxable_retro,
        )
        .unwrap();
        assert_eq!(certified.resolved_annex_url, None);

        let nontaxable_retro = RetroTotals {
            delta_base_won: 0,
            delta_overtime_won: 0,
            delta_taxable_won: 0,
            delta_nontaxable_won: 100_000,
            total_gross_delta_won: 100_000,
        };
        let nontax = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &nontaxable_retro,
        )
        .unwrap();
        assert_eq!(nontax.calc.gross_won, 3_300_000);
        assert_eq!(nontax.folded.taxable_won, Some(3_000_000));
    }
}
