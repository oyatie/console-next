// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use Rounding::*;

mod offsets;

fn item(code: &str, bucket: Bucket, rate: u64, units: u64, factor: u32) -> Item {
    Item {
        code: code.to_owned(),
        time_offset_for: None,
        bucket,
        rate_won: rate,
        supplement_won: 0,
        divisor: 1,
        units_micros: units,
        units_divisor: 1,
        factor_bps: factor,
        rounding: Exact,
    }
}

fn calculate(items: Vec<Item>, subtotal_rounding: Rounding) -> Result<Totals, KernelError> {
    Earnings {
        items,
        subtotal_rounding,
    }
    .calculate()
}

#[test]
fn hourly_premiums_fixed_amounts_and_a_distinct_rate_basis() {
    let mut night = item("night", Bucket::Premium, 12000, 1_500_000, 5000);
    night.supplement_won = 20_900;
    night.divisor = 209;
    let totals = calculate(
        vec![
            item("base", Bucket::Base, 12000, 160_000_000, 10000),
            item("meal", Bucket::Meal, 150000, 1_000_000, 10000),
            item("ordinary", Bucket::Premium, 12000, 2_500_000, 15000),
            item("special", Bucket::Premium, 12000, 750_000, 20000),
            night,
            item("transport", Bucket::Allowance, 30000, 1_000_000, 10000),
            item("rôle", Bucket::Allowance, 50000, 1_000_000, 10000),
        ],
        Exact,
    )
    .unwrap();
    assert_eq!(
        totals,
        Totals {
            base_pay_won: 1_920_000,
            overtime_pay_won: 45_000 + 18_000 + 9_075,
            meal_allowance_won: 150_000,
            allowance_won: 80_000,
            monthly_gross_pay_won: 2_222_075,
        }
    );
}

#[test]
fn exact_until_the_declared_boundary_and_no_implicit_rounding() {
    let half = |id| item(id, Bucket::Premium, 5, 1_000_000, 5000);
    assert!(calculate(vec![half("A")], Exact).is_err());
    let rounded = |mode| {
        calculate(vec![half("A"), half("B")], mode)
            .unwrap()
            .overtime_pay_won
    };
    assert_eq!(rounded(Exact), 5);
    assert_eq!(rounded(NearestTen), 10);
    assert_eq!(rounded(UpTen), 10);
    assert_eq!(rounded(DownTen), 0);
    for (mode, expected) in [(UpWon, 6), (DownWon, 4), (NearestWon, 6)] {
        let mut items = vec![half("A"), half("B")];
        for line in &mut items {
            line.rounding = mode;
        }
        assert_eq!(calculate(items, Exact).unwrap().overtime_pay_won, expected);
    }
    let fraction = |code, divisor| Item {
        supplement_won: 1,
        divisor,
        ..item(code, Bucket::Base, 0, 1_000_000, 10000)
    };
    let mixed = vec![fraction("A", 2), fraction("B", 3), fraction("C", 6)];
    assert_eq!(calculate(mixed, Exact).unwrap().base_pay_won, 1);
}

#[test]
fn rejects_ambiguous_invalid_or_out_of_range_inputs() {
    let base = || item("monthly", Bucket::Base, MAX_EXACT, 1_000_000, 10000);
    assert_eq!(
        calculate(vec![base()], Exact)
            .unwrap()
            .monthly_gross_pay_won,
        9_007_199_254_740_991
    );
    assert!(calculate(vec![], Exact).is_err());
    assert!(calculate(vec![base(), base()], Exact).is_err());
    assert!(
        calculate(
            vec![base(), item("A", Bucket::Allowance, 1, 1_000_000, 10000)],
            Exact
        )
        .is_err()
    );
    for bad in [
        Item {
            code: " ".into(),
            ..base()
        },
        Item {
            code: "A\tB".into(),
            ..base()
        },
        Item {
            rate_won: MAX_EXACT + 1,
            ..base()
        },
        Item {
            divisor: 0,
            ..base()
        },
        Item {
            factor_bps: 0,
            ..base()
        },
        Item {
            units_micros: MAX_EXACT,
            divisor: u32::MAX,
            factor_bps: u32::MAX,
            ..base()
        },
    ] {
        assert!(calculate(vec![bad], Exact).is_err());
    }
}

#[test]
fn issued_items_reconcile_without_allocating_rounding_differences() {
    let statement = Earnings {
        subtotal_rounding: Rounding::NearestWon,
        items: vec![
            item("A", Bucket::Base, 12000, 1_500_000, 10000),
            item("B", Bucket::Allowance, 1000, 1_000_000, 10000),
            item("night", Bucket::Premium, 5, 1_000_000, 5000),
            item("special", Bucket::Premium, 5, 1_000_000, 5000),
            item("C", Bucket::Allowance, 700, 1_000_000, 10000),
        ],
    }
    .statement()
    .unwrap()
    .1;
    assert_eq!(statement.len(), 4);
    assert_eq!(statement[0].amount_won, 18000);
    assert_eq!(statement[1].codes, ["night", "special"]);
    assert_eq!(statement[1].amount_won, 5);
    assert_eq!(statement[2].codes, ["B"]);
    assert_eq!(statement[3].codes, ["C"]);
    let rounded = Earnings {
        subtotal_rounding: Rounding::UpTen,
        items: vec![item("fixed", Bucket::Allowance, 12, 1_000_000, 10000)],
    }
    .statement()
    .unwrap()
    .1;
    assert_eq!(rounded[0].amount_won, 20);
}

#[test]
fn exact_minutes_and_prorated_quantities_do_not_round_before_the_rate() {
    let mut minute = item("minute", Bucket::Base, 15000, 1_000_000, 10_000);
    minute.units_divisor = 60;
    minute.rounding = UpWon;
    // Prematurely converting to 0.016667 of an hour would produce 251 won.
    let mut proration = item("prorated", Bucket::Allowance, 200000, 17_000_000, 10_000);
    proration.units_divisor = 31;
    proration.rounding = NearestWon;
    let earnings = Earnings {
        subtotal_rounding: Exact,
        items: vec![minute, proration],
    };
    assert_eq!(earnings.version(), 2);
    let (totals, statement) = earnings.statement().unwrap();
    assert_eq!(totals.base_pay_won, 250);
    assert_eq!(totals.allowance_won, 109677);
    assert_eq!(statement[0].amount_won, 250);
    assert_eq!(statement[1].amount_won, 109677);
    let mut missing = item("invalid", Bucket::Base, 15000, 1_000_000, 10000);
    missing.units_divisor = 0;
    assert!(calculate(vec![missing], NearestWon).is_err());
}

#[test]
fn validate_issued_buckets_before_and_after_signed_retro() {
    let mut rows = vec![
        StatementItem {
            time_offset_for: None,
            bucket: Bucket::Base,
            codes: vec!["regular".into()],
            amount_won: 900,
        },
        StatementItem {
            time_offset_for: None,
            bucket: Bucket::Premium,
            codes: vec!["night".into(), "extra".into()],
            amount_won: 100,
        },
    ];
    let matches = |list: &[StatementItem]| {
        StatementItem::matches_calculation(list, Some(900), Some(100), Some(0), -10, 990)
    };
    assert!(matches(&rows));
    assert!(StatementItem::matches_calculation(
        &rows,
        Some(900),
        Some(100),
        Some(0),
        20,
        1020
    ));
    assert!(!StatementItem::matches_calculation(
        &rows,
        None,
        Some(100),
        Some(0),
        -10,
        990
    ));
    rows[1].bucket = Bucket::Allowance;
    assert!(!matches(&rows));
    rows[1].bucket = Bucket::Premium;
    rows[1].codes.push("regular".into());
    assert!(!matches(&rows));
    rows[1].codes.clear();
    assert!(!matches(&rows));
    assert!(!matches(&[]));
}
