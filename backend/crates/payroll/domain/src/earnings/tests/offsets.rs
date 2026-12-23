// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

fn source() -> Earnings {
    let offset = |code, minutes: u64| {
        let mut row = item(code, Bucket::Base, 10_001, minutes * 1_000_000, 10_000);
        row.time_offset_for = Some("regular".into());
        row.units_divisor = 60;
        row.rounding = NearestWon;
        row
    };
    Earnings {
        subtotal_rounding: NearestWon,
        items: vec![
            offset("short", 30),
            item("regular", Bucket::Base, 10_001, 1_000_000, 10_000),
            item("other", Bucket::Base, 50_000, 1_000_000, 10_000),
            offset("later", 15),
            item("extra", Bucket::Premium, 2_000, 1_000_000, 10_000),
        ],
    }
}

#[test]
fn subtracts_only_settled_time_from_its_own_base_and_preserves_signs_on_issue() {
    let source = source();
    assert_eq!(source.version(), 3);
    let (totals, rows) = source.statement().unwrap();
    assert_eq!(totals.base_pay_won, 52_500);
    assert_eq!(totals.monthly_gross_pay_won, 54_500);
    assert_eq!(rows[0].amount_won, -5001);
    assert_eq!(rows[0].time_offset_for.as_deref(), Some("regular"));
    assert_eq!(rows[3].amount_won, -2500);
    let matches = |items: &[StatementItem]| {
        StatementItem::matches_calculation(items, Some(52_500), Some(2000), Some(0), -100, 54_400)
    };
    assert!(matches(&rows));
    let mut changed = rows.clone();
    changed[0].time_offset_for = None;
    assert!(!matches(&changed));
    changed[0].time_offset_for = Some("extra".into());
    assert!(!matches(&changed));
    changed[0].time_offset_for = Some("later".into());
    assert!(!matches(&changed));
    let mut excess = rows.clone();
    excess[1].amount_won -= 3000;
    excess[2].amount_won += 3000;
    assert!(!matches(&excess));
}

#[test]
fn refuses_uncovered_or_ambiguous_adjustments_and_rounding_that_hides_a_line() {
    for change in [
        |s: &mut Earnings| s.items[0].units_micros = 46_000_000,
        |s: &mut Earnings| s.items[0].units_micros = 0,
        |s: &mut Earnings| s.items[0].time_offset_for = Some("short".into()),
        |s: &mut Earnings| s.items[0].time_offset_for = Some("extra".into()),
        |s: &mut Earnings| s.items[0].time_offset_for = Some("other employee".into()),
        |s: &mut Earnings| s.items[0].factor_bps = 10001,
        |s: &mut Earnings| s.items[0].bucket = Bucket::Premium,
        |s: &mut Earnings| s.items[0].rounding = Exact,
        |s: &mut Earnings| s.items[1].units_micros = 1_500_000,
        |s: &mut Earnings| s.items[2].rate_won = MAX_EXACT,
        |s: &mut Earnings| {
            s.items[2].rate_won = 50_001;
            s.subtotal_rounding = DownTen;
        },
    ] {
        let mut input = source();
        change(&mut input);
        assert!(input.calculate().is_err());
        assert!(input.statement().is_err());
    }
}

/// A salaried target of one unit, with 30 minutes deducted at its hourly rate.
fn salaried(units_micros: u64, units_divisor: u32) -> Earnings {
    let mut salary = item("regular", Bucket::Base, 3_000_000, units_micros, 10_000);
    salary.units_divisor = units_divisor;
    salary.rounding = NearestWon;
    let mut time = item("short", Bucket::Base, 0, 30_000_000, 10_000);
    time.time_offset_for = Some("regular".into());
    time.supplement_won = 3_000_000;
    time.divisor = 209;
    time.units_divisor = 60;
    time.rounding = DownWon;
    Earnings {
        subtotal_rounding: NearestWon,
        items: vec![salary, time],
    }
}

#[test]
fn time_paid_by_the_hour_is_deducted_at_the_rate_it_was_paid() {
    let hourly = |change: fn(&mut Item)| {
        let mut worked = item("regular", Bucket::Base, 15_000, 100_000_000, 10_000);
        worked.supplement_won = 209_000;
        worked.divisor = 209;
        let mut time = item("late", Bucket::Base, 15_000, 30_000_000, 10_000);
        time.supplement_won = 209_000;
        time.divisor = 209;
        time.units_divisor = 60;
        time.time_offset_for = Some("regular".into());
        change(&mut time);
        Earnings {
            subtotal_rounding: NearestWon,
            items: vec![time, worked],
        }
        .calculate()
    };
    // 16,000 won an hour with the supplement: 100 hours less half an hour.
    assert_eq!(hourly(|_| ()).unwrap().base_pay_won, 1_592_000);
    for change in [
        |time: &mut Item| time.rate_won = 20_000,
        |time: &mut Item| time.rate_won = 10_000,
        |time: &mut Item| time.supplement_won = 0,
        |time: &mut Item| time.divisor = 209_000,
    ] {
        let refused = hourly(change).unwrap_err();
        assert_eq!(refused.code, Some("payroll_time_rate_mismatch"));
        assert!(refused.message.contains("late"), "{}", refused.message);
    }
}

#[test]
fn a_monthly_salary_is_reduced_at_its_converted_hourly_rate() {
    // 3,000,000 / 209 hours for half an hour is 7,177.03 won.
    let whole = salaried(1_000_000, 1).calculate().unwrap();
    assert_eq!(whole.base_pay_won, 3_000_000 - 7_177);
    // Seventeen of 31 days of the same salary: 1,645,161.29 won.
    let joined = salaried(17_000_000, 31).calculate().unwrap();
    assert_eq!(joined.base_pay_won, 1_645_161 - 7_177);
}
