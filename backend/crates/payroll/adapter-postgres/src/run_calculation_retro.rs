// SPDX-License-Identifier: LicenseRef-Proprietary
//! Pure line-calculation composition folding retroactive adjustments and
//! revalidating or recomputing NTS withholding before statutory insurance math.
//! `PROVISIONAL_SETTLEMENT` lines are applied post-insurance so they never
//! distort the four major social-insurance remuneration bases.

use console_payroll_domain::earned_withholding::{
    RetroWithholdingError, resolve_withholding_for_retro,
};
use console_payroll_domain::retro::{FoldedRetroAmounts, fold_retro_into_amounts};
use console_payroll_domain::{LineCalculation, whole_national_pension_won};
use time::Date;

use super::super::{LineCalculationInput, SourceAmounts};
use crate::retro::EmployeeRunAdjustments;

pub(super) struct ComputedLine {
    pub(super) folded: FoldedRetroAmounts,
    pub(super) calc: LineCalculation,
    pub(super) resolved_annex_url: Option<&'static str>,
    pub(super) provisional_settlement_won: i64,
    pub(super) total_deductions_won: i64,
    pub(super) net_won: i64,
    /// The remuneration the insurance premiums were rated on, and the declared
    /// pension income, kept so a settlement recomputes from the same inputs.
    pub(super) insurance_basis_won: i64,
    pub(super) pension_standard_monthly_income_won: Option<i64>,
    /// The pension of somebody over 60 if they go on, while nobody has said whether they do.
    pub(super) continues_won: Option<i64>,
}

pub(super) fn compute_line_with_retro(
    pay_date: Date,
    period_end: Date,
    amounts: SourceAmounts,
    adjustments: &EmployeeRunAdjustments,
    use_taxable_basis: bool,
) -> Result<ComputedLine, String> {
    let retro = &adjustments.retro;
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
    // Pay for several months is not one month's wage: looking the simplified table up on
    // this month's wage plus all of it over-withholds. Without the per-period computation
    // for such pay, only a tax row certified for the folded taxable pay is used. A retro
    // larger than a whole month's base cannot be one month's difference, whatever its row says.
    let one_month_base = amounts.base_pay_won.unwrap_or(pre_retro_taxable_won);
    if retro.delta_taxable_won != 0
        && (adjustments.taxable_source_months > 1
            || retro.delta_taxable_won.unsigned_abs() > one_month_base.unsigned_abs())
        && amounts.certified_taxable_won != Some(folded_taxable_won)
    {
        return Err("NTS_WITHHOLDING_RETRO_SPANS_MONTHS".to_owned());
    }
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
    // Premiums are rated on this month's remuneration, before retro pay: the insurers
    // settle retro pay in the annual remuneration total, so rating it here as well would
    // collect it twice. The deductions are worked out on the pre-retro pay and then taken
    // from the folded gross, which carries the retro pay.
    let effective_taxable = if use_taxable_basis {
        amounts.taxable_won
    } else {
        None
    };
    let insurance_basis_won = effective_taxable.unwrap_or(amounts.gross_won);
    let pension_standard_monthly_income_won = amounts.pension_standard_monthly_income_won;
    let rated = LineCalculation::with_monthly_premiums(
        LineCalculationInput {
            pay_date,
            gross_won: amounts.gross_won,
            taxable_won: effective_taxable,
            pension_standard_monthly_income_won,
            tax_row: resolved_tax_row,
        },
        period_end,
        |code| adjustments.unowed.share(code),
    )
    .map_err(|err| format!("CALCULATION_REJECTED: {}", err.message))?;
    let continues_won = (adjustments.unowed.undecided)
        .then(|| {
            let base = pension_standard_monthly_income_won;
            whole_national_pension_won(base, insurance_basis_won, period_end)
        })
        .transpose()
        .map_err(|err| format!("CALCULATION_REJECTED: {}", err.message))?;
    let net_won = folded
        .gross_won
        .checked_sub(rated.total_employee_deductions_won)
        .filter(|net| *net >= 0)
        .ok_or_else(|| "CALCULATION_REJECTED: deductions exceed gross wage".to_owned())?;
    let calc = LineCalculation {
        gross_won: folded.gross_won,
        net_won,
        ..rated
    };

    // Apply provisional-rate difference settlement strictly post-insurance.
    let settlement_won = adjustments.provisional_settlement_won;
    let total_deductions_won = calc
        .total_employee_deductions_won
        .checked_sub(settlement_won)
        .ok_or_else(|| {
            "CALCULATION_REJECTED: provisional settlement deduction overflow".to_owned()
        })?;
    // A refund can return what this line withholds, never more: the rest is a
    // separate payment, not a negative deduction.
    if total_deductions_won < 0 {
        return Err("PROVISIONAL_SETTLEMENT_EXCEEDS_DEDUCTIONS".to_owned());
    }
    let net_won = calc
        .net_won
        .checked_add(settlement_won)
        .ok_or_else(|| "CALCULATION_REJECTED: provisional settlement net overflow".to_owned())?;
    if net_won < 0 {
        return Err(
            "CALCULATION_REJECTED: provisional settlement cannot reduce net pay below zero"
                .to_owned(),
        );
    }

    Ok(ComputedLine {
        folded,
        calc,
        resolved_annex_url,
        provisional_settlement_won: settlement_won,
        total_deductions_won,
        net_won,
        insurance_basis_won,
        pension_standard_monthly_income_won,
        continues_won,
    })
}

#[cfg(test)]
mod tests {
    use super::super::super::SourceAmounts;
    use super::compute_line_with_retro;
    use crate::retro::{EmployeeRunAdjustments, Unowed};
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

    /// A 200,000 won meal allowance at the cap: the release rates the premiums on
    /// taxable pay, without it on gross.
    #[test]
    fn the_taxable_basis_release_rates_premiums_on_taxable_pay() {
        let none = EmployeeRunAdjustments {
            retro: RetroTotals::default(),
            provisional_settlement_won: 0,
            taxable_source_months: 0,
            unowed: Unowed::default(),
        };
        let line = |on: bool| {
            compute_line_with_retro(
                date!(2026 - 06 - 25),
                date!(2026 - 06 - 30),
                base_amounts(None, None),
                &none,
                on,
            )
            .unwrap()
        };
        let (on, off) = (line(true), line(false));
        assert_eq!(
            (on.insurance_basis_won, off.insurance_basis_won),
            (3_000_000, 3_200_000)
        );
        let amount = |line: &super::ComputedLine, code: DeductionCode| {
            line.calc
                .lines
                .iter()
                .find(|d| d.code == code)
                .map(|d| d.amount_won)
                .unwrap()
        };
        // 2026 employee shares: pension 4.75%, health 3.595%, care 13.14% of health, EI 0.9%.
        for (code, with_release, without) in [
            (DeductionCode::NationalPension, 142_500, 152_000),
            (DeductionCode::HealthInsurance, 107_850, 115_040),
            (DeductionCode::LongTermCare, 14_170, 15_110),
            (DeductionCode::EmploymentInsurance, 27_000, 28_800),
        ] {
            assert_eq!(
                (amount(&on, code), amount(&off, code)),
                (with_release, without),
                "{code:?}"
            );
        }
    }

    #[test]
    fn taxable_retro_blocks_stale_static_row_and_recomputes_annex_or_accepts_certified() {
        let pay_date = date!(2026 - 06 - 25);
        let period_end = date!(2026 - 06 - 30);
        let taxable_retro = EmployeeRunAdjustments {
            retro: RetroTotals {
                delta_base_won: 500_000,
                delta_overtime_won: 0,
                delta_taxable_won: 500_000,
                delta_nontaxable_won: 0,
                total_gross_delta_won: 500_000,
            },
            provisional_settlement_won: 0,
            taxable_source_months: 1,
            unowed: Unowed::default(),
        };

        let stale = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &taxable_retro,
            true,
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
            true,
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
        assert_eq!(recomputed.folded.retro_adjustment_won, 500_000);

        let certified = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, Some(3_500_000)),
            &taxable_retro,
            true,
        )
        .unwrap();
        assert_eq!(certified.resolved_annex_url, None);
    }

    /// Retro pay in either direction leaves this month's premiums alone: a 300,000 recovery
    /// lowers gross and net, never the 3,000,000 the premiums are rated on.
    #[test]
    fn retro_pay_either_way_keeps_premiums_on_this_months_pay() {
        let pay_date = date!(2026 - 06 - 25);
        let period_end = date!(2026 - 06 - 30);
        let line = |won: i64| {
            let adjustments = EmployeeRunAdjustments {
                retro: RetroTotals {
                    delta_base_won: won,
                    delta_overtime_won: 0,
                    delta_taxable_won: won,
                    delta_nontaxable_won: 0,
                    total_gross_delta_won: won,
                },
                provisional_settlement_won: 0,
                taxable_source_months: usize::from(won != 0),
                unowed: Unowed::default(),
            };
            let certified = Some(3_000_000 + won);
            compute_line_with_retro(
                pay_date,
                period_end,
                base_amounts(None, certified),
                &adjustments,
                true,
            )
            .unwrap()
        };
        let (flat, raised, recovered) = (line(0), line(500_000), line(-300_000));
        for computed in [&raised, &recovered] {
            assert_eq!(computed.insurance_basis_won, 3_000_000);
            assert_eq!(computed.calc.lines, flat.calc.lines);
        }
        assert_eq!(raised.calc.gross_won, 3_700_000);
        assert_eq!(recovered.calc.gross_won, 2_900_000);
        assert_eq!(recovered.net_won, 2_900_000 - flat.total_deductions_won);
    }

    #[test]
    fn a_refund_larger_than_the_line_deductions_blocks_the_line() {
        let pay_date = date!(2026 - 06 - 25);
        let period_end = date!(2026 - 06 - 30);
        let baseline = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &EmployeeRunAdjustments::default(),
            true,
        )
        .unwrap();
        let refund = |won| EmployeeRunAdjustments {
            retro: RetroTotals::default(),
            provisional_settlement_won: won,
            taxable_source_months: 0,
            unowed: Unowed::default(),
        };
        let all = baseline.total_deductions_won;
        let exact = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &refund(all),
            true,
        )
        .unwrap();
        assert_eq!(exact.total_deductions_won, 0);
        assert_eq!(exact.net_won, exact.calc.gross_won);
        let over = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &refund(all + 1),
            true,
        );
        assert_eq!(
            over.err().as_deref(),
            Some("PROVISIONAL_SETTLEMENT_EXCEEDS_DEDUCTIONS")
        );
    }

    #[test]
    fn provisional_settlement_never_alters_social_insurance_basis() {
        let pay_date = date!(2026 - 06 - 25);
        let period_end = date!(2026 - 06 - 30);
        let baseline = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &EmployeeRunAdjustments::default(),
            true,
        )
        .unwrap();
        let settled = compute_line_with_retro(
            pay_date,
            period_end,
            base_amounts(None, None),
            &EmployeeRunAdjustments {
                retro: RetroTotals::default(),
                provisional_settlement_won: -2_950,
                taxable_source_months: 0,
                unowed: Unowed::default(),
            },
            true,
        )
        .unwrap();

        assert_eq!(settled.calc.gross_won, baseline.calc.gross_won);
        assert_eq!(settled.calc.lines, baseline.calc.lines);
        assert_eq!(
            settled.total_deductions_won,
            baseline.total_deductions_won + 2_950
        );
        assert_eq!(settled.net_won, baseline.net_won - 2_950);
        assert_eq!(
            settled.calc.gross_won - settled.total_deductions_won,
            settled.net_won
        );
    }
}
