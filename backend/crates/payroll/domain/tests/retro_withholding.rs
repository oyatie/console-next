// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_domain::earned_withholding::{
    MonthlyWithholdingFacts, RetroWithholdingError, earned_withholding,
    resolve_withholding_for_retro,
};
use console_payroll_domain::{VerifiedNtsTaxRow, withholding_table_instrument_on};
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
fn zero_or_nontaxable_retro_preserves_base_tax_row() {
    let pay_date = date!(2026 - 06 - 25);
    let base = sample_tax_row();
    let (resolved, url) =
        resolve_withholding_for_retro(pay_date, 3_000_000, 3_000_000, 0, base.clone(), None, None)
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

#[test]
fn annex_wage_cannot_exceed_taxable_pay_with_or_without_a_retro() {
    for delta in [0, 1_000, -1_000] {
        let result = resolve_withholding_for_retro(
            date!(2026 - 06 - 25),
            3_000_000,
            3_000_000 + delta,
            delta,
            sample_tax_row(),
            Some(sample_annex(3_200_000)),
            None,
        );
        assert!(matches!(
            result,
            Err(RetroWithholdingError::AnnexLookupFailed(_))
        ));
    }
}
