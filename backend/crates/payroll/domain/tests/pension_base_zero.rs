// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! A pension base of 0 says that the person is not insured; any other base below the lower limit is raised to it.
use console_payroll_domain::{
    DeductionCode, LineCalculationInput, VerifiedNtsTaxRow, build_line_calculation,
    national_pension_income_threshold_on,
};
use time::macros::date;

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

/// The amount is set for three years at a time, so the day after its last one has none until it is looked up.
#[test]
fn short_hours_are_insured_from_an_amount_with_an_end() {
    let on = |day| national_pension_income_threshold_on(day).map(|threshold| threshold.amount_won);
    assert_eq!(on(date!(2022 - 01 - 01)).unwrap(), 2_200_000);
    assert_eq!(on(date!(2028 - 06 - 30)).unwrap(), 2_200_000);
    assert!(on(date!(2028 - 07 - 01)).is_err());
}
