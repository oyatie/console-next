// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! A pension base of 0 says that the person is not insured; any other base below the lower limit is raised to it.
use console_payroll_domain::{
    DeductionCode, LineCalculation, LineCalculationInput, PremiumShare, VerifiedNtsTaxRow,
    build_line_calculation, national_pension_income_threshold_on,
    national_pension_income_thresholds, whole_national_pension_won,
};
use time::{Duration, OffsetDateTime, macros::date};

/// Worked out by hand for a pay of 2,800,000 won in November 2026: the base in the lower and upper limit
/// (410,000 and 6,590,000) without its hundreds, times 9.5 percent, half of it, each without its last won.
#[test]
fn a_base_of_zero_takes_no_pension_and_every_other_base_keeps_the_limits() {
    for (declared, pension) in [
        (None, 133_000),
        (Some(0), 0),
        (Some(1), 19_470),
        (Some(409_999), 19_470),
        (Some(410_000), 19_470),
        (Some(411_999), 19_520),
        (Some(2_950_000), 140_120),
        (Some(9_000_000), 313_020),
    ] {
        let line = build_line_calculation(LineCalculationInput {
            pay_date: date!(2026 - 11 - 30),
            gross_won: 2_800_000,
            taxable_won: None,
            pension_standard_monthly_income_won: declared,
            tax_row: VerifiedNtsTaxRow {
                table_version: "2026".into(),
                monthly_income_tax_won: 0,
                local_income_tax_won: 0,
            },
        })
        .unwrap();
        let taken: i64 = (line.lines.iter())
            .filter(|deduction| deduction.code == DeductionCode::NationalPension)
            .map(|deduction| deduction.amount_won)
            .sum();
        assert_eq!(taken, pension, "{declared:?}");
        // The other insurances follow the pay, whatever the pension base says.
        let others = line.total_employee_deductions_won - taken;
        assert_eq!(others, 100_660 + 13_220 + 25_200, "{declared:?}");
        assert_eq!(line.net_won, 2_800_000 - others - pension, "{declared:?}");
    }
}

/// The least pension, 19,470 won, is more than a few hours of the month somebody starts in pay: 10,000 won, of which
/// only the 0.9 percent of employment insurance is owed.
#[test]
fn a_month_that_owes_no_premiums_leaves_little_pay_as_it_is() {
    let day = date!(2026 - 11 - 30);
    let input = LineCalculationInput {
        pay_date: day,
        gross_won: 10_000,
        taxable_won: None,
        pension_standard_monthly_income_won: None,
        tax_row: VerifiedNtsTaxRow {
            table_version: "2026".into(),
            monthly_income_tax_won: 0,
            local_income_tax_won: 0,
        },
    };
    assert!(build_line_calculation(input.clone()).is_err());
    let line =
        LineCalculation::with_monthly_premiums(input, day, |_| PremiumShare::Nothing).unwrap();
    assert_eq!((line.net_won, line.lines.len()), (9_910, 6));
}

/// Whoever goes on after 60 pays it alone, worked out by hand for a pay of 3,200,000 won in June 2026: 9.5 percent of
/// the base in its limits (400,000 and 6,370,000) without its hundreds, cut to 10 won once and not half by half.
#[test]
fn whoever_goes_on_of_their_own_will_pays_the_whole_pension() {
    for (declared, whole) in [
        (None, 304_000),
        (Some(3_200_999), 304_000),
        (Some(3_201_000), 304_090),
        (Some(1), 38_000),
        (Some(9_000_000), 605_150),
        (Some(0), 0),
    ] {
        let day = date!(2026 - 06 - 30);
        let won = whole_national_pension_won(declared, 3_200_000, day).unwrap();
        assert_eq!(won, whole, "{declared:?}");
    }
}

/// The amount is set for three years at a time, so the day after its last one has none until it is looked up.
#[test]
fn short_hours_are_insured_from_an_amount_with_an_end() {
    let on = |day| national_pension_income_threshold_on(day).map(|threshold| threshold.amount_won);
    assert_eq!(on(date!(2022 - 01 - 01)).unwrap(), 2_200_000);
    assert_eq!(on(date!(2028 - 06 - 30)).unwrap(), 2_200_000);
    assert!(on(date!(2028 - 07 - 01)).is_err());
}

/// The amount has no register row, so the statutory coverage watches cannot see it: its notice is to be read by the
/// deadline of the 2027 figures, and the next amount 90 days before it applies.
#[test]
fn the_income_of_short_hours_is_read_again_in_time() {
    let threshold = *national_pension_income_thresholds().last().unwrap();
    let read_by = if threshold.provisional {
        date!(2027 - 01 - 29)
    } else {
        threshold.period.to_exclusive.unwrap() - Duration::days(90)
    };
    assert!(
        OffsetDateTime::now_utc().date() < read_by,
        "EXPIRED: read the minister's notice of the income from which short hours are insured (search words in \
         docs/ops/korean-payroll-source-review.md), then settle premium_bands.rs"
    );
}
