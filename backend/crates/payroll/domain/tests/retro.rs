// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_domain::retro::{
    RetroDelta, RetroDiffInput, RetroTotals, aggregate_retro_adjustments, compute_retro_diff,
    fold_retro_into_amounts, validate_source_period,
};

#[test]
fn retro_diff_computes_exact_integer_won_across_months() {
    let diff = compute_retro_diff(RetroDiffInput {
        old_base_won: 3_000_000,
        new_base_won: 3_200_000,
        old_overtime_won: 150_000,
        new_overtime_won: 175_000,
        old_taxable_allowance_won: 100_000,
        new_taxable_allowance_won: 100_000,
        old_nontaxable_won: 100_000,
        new_nontaxable_won: 200_000,
        months: 3,
    })
    .unwrap();
    assert_eq!(diff.delta_base_won, 600_000);
    assert_eq!(diff.delta_overtime_won, 75_000);
    assert_eq!(diff.delta_other_taxable_won, 0);
    assert_eq!(diff.taxable_won().unwrap(), 675_000);
    assert_eq!(diff.delta_nontaxable_won, 300_000);
    assert_eq!(diff.total_gross_delta_won().unwrap(), 975_000);
}

#[test]
fn base_overtime_and_other_taxable_deltas_all_reach_gross_once() {
    // A backdated raise with an allowance change: every component counts once,
    // through validation, aggregation of re-read rows and the fold.
    let recorded = RetroDelta {
        delta_base_won: 200_000,
        delta_overtime_won: 50_000,
        delta_other_taxable_won: 30_000,
        delta_nontaxable_won: 10_000,
    }
    .validate()
    .unwrap();
    assert_eq!(recorded.taxable_won().unwrap(), 280_000);
    assert_eq!(recorded.total_gross_delta_won().unwrap(), 290_000);
    // Re-validating a stored row must not change it.
    assert_eq!(recorded.validate().unwrap(), recorded);

    let totals = aggregate_retro_adjustments(&[recorded, recorded.validate().unwrap()]).unwrap();
    assert_eq!(totals.delta_taxable_won, 560_000);
    assert_eq!(totals.total_gross_delta_won, 580_000);

    let folded =
        fold_retro_into_amounts(3_000_000, Some(3_000_000), Some(3_000_000), None, &totals)
            .unwrap();
    assert_eq!(folded.gross_won, 3_580_000);
    assert_eq!(folded.taxable_won, Some(3_560_000));
    assert_eq!(folded.retro_adjustment_won, 580_000);
}

#[test]
fn allowance_only_diff_keeps_other_taxable_apart_from_base() {
    let diff = compute_retro_diff(RetroDiffInput {
        old_base_won: 3_000_000,
        new_base_won: 3_000_000,
        old_overtime_won: 0,
        new_overtime_won: 0,
        old_taxable_allowance_won: 100_000,
        new_taxable_allowance_won: 130_000,
        old_nontaxable_won: 0,
        new_nontaxable_won: 0,
        months: 2,
    })
    .unwrap();
    assert_eq!(diff.delta_base_won, 0);
    assert_eq!(diff.delta_other_taxable_won, 60_000);
    assert_eq!(diff.total_gross_delta_won().unwrap(), 60_000);
}

#[test]
fn aggregate_and_fold_preserve_non_overlapping_breakdown_and_gross_identity() {
    let totals = aggregate_retro_adjustments(&[
        RetroDelta {
            delta_base_won: 200_000,
            delta_overtime_won: 50_000,
            delta_other_taxable_won: 0,
            delta_nontaxable_won: 100_000,
        },
        RetroDelta {
            delta_base_won: -50_000,
            delta_overtime_won: 0,
            delta_other_taxable_won: 0,
            delta_nontaxable_won: 0,
        },
    ])
    .unwrap();
    assert_eq!(totals.delta_base_won, 150_000);
    assert_eq!(totals.delta_overtime_won, 50_000);
    assert_eq!(totals.delta_taxable_won, 200_000);
    assert_eq!(totals.delta_nontaxable_won, 100_000);
    assert_eq!(totals.total_gross_delta_won, 300_000);

    let meal_allowance_won = 200_000_i64;
    let folded = fold_retro_into_amounts(
        3_500_000,
        Some(3_300_000),
        Some(3_000_000),
        Some(300_000),
        &totals,
    )
    .unwrap();
    assert_eq!(folded.gross_won, 3_800_000);
    assert_eq!(folded.taxable_won, Some(3_500_000));
    assert_eq!(folded.base_pay_won, Some(3_000_000));
    assert_eq!(folded.overtime_pay_won, Some(300_000));
    assert_eq!(folded.retro_adjustment_won, 300_000);
    let other_allowance_won = folded.gross_won
        - folded.base_pay_won.unwrap()
        - folded.overtime_pay_won.unwrap()
        - meal_allowance_won
        - folded.retro_adjustment_won;
    assert_eq!(other_allowance_won, 0);
}

#[test]
fn allows_negative_overtime_retro_clawback_when_current_overtime_is_zero() {
    let clawback = aggregate_retro_adjustments(&[RetroDelta {
        delta_base_won: 0,
        delta_overtime_won: -80_000,
        delta_other_taxable_won: 0,
        delta_nontaxable_won: 0,
    }])
    .unwrap();
    let folded = fold_retro_into_amounts(
        3_200_000,
        Some(3_000_000),
        Some(3_000_000),
        Some(0),
        &clawback,
    )
    .unwrap();
    assert_eq!(folded.gross_won, 3_120_000);
    assert_eq!(folded.taxable_won, Some(2_920_000));
    assert_eq!(folded.base_pay_won, Some(3_000_000));
    assert_eq!(folded.overtime_pay_won, Some(0));
    assert_eq!(folded.retro_adjustment_won, -80_000);
}

#[test]
fn rejects_zero_deltas_negative_gross_and_invalid_period() {
    assert!(RetroDelta::default().validate().is_err());
    assert!(validate_source_period("2026-13").is_err());
    assert_eq!(validate_source_period("2026-09").unwrap(), "2026-09");
    let neg = RetroTotals {
        delta_base_won: -4_000_000,
        delta_overtime_won: 0,
        delta_taxable_won: -4_000_000,
        delta_nontaxable_won: 0,
        total_gross_delta_won: -4_000_000,
    };
    assert!(
        fold_retro_into_amounts(3_000_000, Some(3_000_000), Some(3_000_000), None, &neg).is_err()
    );
}
