// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::KernelError;
use console_payroll_domain::earned_withholding::{MonthlyWithholdingFacts, earned_withholding};
use time::macros::date;

fn facts(wage: i64, family: u32, children: u32) -> MonthlyWithholdingFacts {
    MonthlyWithholdingFacts {
        withholding_wage_won: wage,
        family_count: family,
        children_8_to_20: children,
        election_percent: 100,
        secondary_workplace: false,
        local_discard_sub_ten_won: true,
    }
}

#[test]
fn official_cells_credits_elections_and_jurisdiction_rounding() -> Result<(), KernelError> {
    let day = date!(2026 - 11 - 29);
    let monthly = |f| {
        earned_withholding(day, f).map(|row| (row.monthly_income_tax_won, row.local_income_tax_won))
    };
    assert_eq!(monthly(facts(769_999, 1, 0))?, (0, 0));
    assert_eq!(monthly(facts(1_059_999, 1, 0))?, (0, 0));
    assert_eq!(monthly(facts(1_060_000, 1, 0))?, (1_040, 100));
    assert_eq!(
        monthly(MonthlyWithholdingFacts {
            election_percent: 80,
            ..facts(1_060_000, 1, 0)
        })?,
        (0, 0)
    );
    assert_eq!(monthly(facts(3_000_000, 1, 0))?, (74_350, 7_430));
    assert_eq!(monthly(facts(3_019_999, 3, 1))?, (11_110, 1_110));
    assert_eq!(monthly(facts(3_000_000, 3, 2))?, (0, 0));
    assert_eq!(
        monthly(MonthlyWithholdingFacts {
            election_percent: 80,
            ..facts(3_000_000, 1, 0)
        })?,
        (59_480, 5_940)
    );
    assert_eq!(
        monthly(MonthlyWithholdingFacts {
            election_percent: 120,
            local_discard_sub_ten_won: false,
            ..facts(3_000_000, 1, 0)
        })?,
        (89_220, 8_922)
    );
    assert_eq!(
        monthly(MonthlyWithholdingFacts {
            secondary_workplace: true,
            ..facts(3_000_000, 3, 2)
        })?,
        (74_350, 7_430)
    );
    assert_eq!(monthly(facts(10_000_000, 12, 0))?, (930_840, 93_080));
    assert_eq!(monthly(facts(10_000_000, 4, 3))?, (1_091_680, 109_160));
    let earlier = earned_withholding(date!(2026 - 02 - 28), facts(3_000_000, 3, 1))?;
    let revised = earned_withholding(date!(2026 - 03 - 01), facts(3_000_000, 3, 1))?;
    assert_eq!(
        (
            earlier.monthly_income_tax_won,
            revised.monthly_income_tax_won
        ),
        (19_440, 11_110)
    );
    assert_ne!(earlier.table_version, revised.table_version);
    Ok(())
}

#[test]
fn exact_upper_bracket_anchors_and_transition() -> Result<(), KernelError> {
    for (wage, addition) in [
        (10_000_000, 0),
        (10_000_001, 25_000),
        (14_000_000, 1_397_000),
        (28_000_000, 6_610_600),
        (30_000_000, 7_394_600),
        (45_000_000, 13_394_600),
        (87_000_000, 31_034_600),
        (88_000_000, 31_484_600),
    ] {
        let row = earned_withholding(date!(2026 - 01 - 01), facts(wage, 1, 0))?;
        assert_eq!(row.monthly_income_tax_won, 1_507_400 + addition, "{wage}");
    }
    Ok(())
}

#[test]
fn incomplete_inconsistent_or_undated_declarations_are_refused() {
    for f in [
        facts(-1, 1, 0),
        facts(3_000_000, 0, 0),
        facts(3_000_000, 2, 2),
        MonthlyWithholdingFacts {
            election_percent: 90,
            ..facts(3_000_000, 1, 0)
        },
    ] {
        assert!(earned_withholding(date!(2026 - 11 - 29), f).is_err());
    }
    assert!(earned_withholding(date!(2028 - 01 - 01), facts(3_000_000, 1, 0)).is_err());
}

#[test]
fn a_2027_pay_date_withholds_from_the_annex_still_in_force() -> Result<(), KernelError> {
    for (wage, family, children) in [(3_000_000, 1, 0), (5_000_000, 4, 2), (12_000_000, 3, 1)] {
        let december = earned_withholding(date!(2026 - 12 - 31), facts(wage, family, children))?;
        let january = earned_withholding(date!(2027 - 01 - 25), facts(wage, family, children))?;
        assert_eq!(january, december, "{wage}");
        assert_eq!(january.table_version, "KR-ANNEX2-2026-10-01");
    }
    Ok(())
}
