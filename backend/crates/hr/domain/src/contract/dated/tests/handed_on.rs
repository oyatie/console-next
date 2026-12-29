// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// A new contract takes over the wage of the one it follows without a gap, for the same hours and work.
#[test]
fn only_a_contract_running_up_to_the_new_one_for_the_same_hours_hands_its_wage_on() {
    use crate::contract::{ContractKind, handed_on};
    let mut last = row(1, None, None);
    last.terms.kind = ContractKind::FixedTerm;
    last.terms.end_date = Some(date!(2026 - 12 - 31));
    let next = |change: &dyn Fn(&mut ContractTerms)| {
        let mut terms = last.terms.clone();
        (terms.start_date, terms.end_date) = (date!(2027 - 01 - 01), None);
        terms.kind = ContractKind::OpenEnded;
        change(&mut terms);
        handed_on(std::slice::from_ref(&last), &terms).is_some()
    };
    assert!(next(&|_| {}), "the renewal for the same week");
    assert!(
        next(&|t| (t.daily_minutes, t.scheduled_days_per_week) = (None, None)),
        "the working day left unstated"
    );
    assert!(!next(&|t| t.start_date = date!(2027 - 01 - 02)), "a gap");
    assert!(
        !next(&|t| t.start_date = date!(2025 - 01 - 01)),
        "an earlier contract"
    );
    assert!(!next(&|t| t.weekly_minutes = Some(1200)), "half the hours");
    assert!(!next(&|t| t.daily_minutes = Some(240)), "shorter days");
    assert!(!next(&|t| t.kind = ContractKind::Daily), "paid by the day");
    assert!(
        !next(&|t| t.kind = ContractKind::ExecutiveMandate),
        "no longer an employee"
    );
}

/// An hourly wage holds for any hours, a daily one for a day of the same length.
#[test]
fn a_wage_goes_on_while_the_time_it_is_for_stays_the_same() {
    use crate::contract::{ContractKind, handed_on};
    let goes_on = |unit: PayUnit, day: Option<i32>, change: &dyn Fn(&mut ContractTerms)| {
        let mut last = row(1, None, None);
        last.terms.kind = ContractKind::PartTime;
        last.terms.end_date = Some(date!(2026 - 12 - 31));
        (last.terms.pay_unit, last.terms.daily_minutes) = (unit, day);
        let mut terms = last.terms.clone();
        (terms.start_date, terms.end_date) = (date!(2027 - 01 - 01), None);
        change(&mut terms);
        handed_on(std::slice::from_ref(&last), &terms).is_some()
    };
    let fewer_days = |t: &mut ContractTerms| {
        (t.weekly_minutes, t.scheduled_days_per_week) = (Some(1440), Some(3));
    };
    let shorter_days = |t: &mut ContractTerms| {
        (t.weekly_minutes, t.daily_minutes) = (Some(1200), Some(240));
    };
    let day = Some(480);
    assert!(goes_on(PayUnit::Hourly, day, &fewer_days));
    assert!(goes_on(PayUnit::Hourly, day, &shorter_days));
    assert!(goes_on(PayUnit::Daily, day, &fewer_days));
    assert!(!goes_on(PayUnit::Daily, day, &shorter_days));
    assert!(!goes_on(PayUnit::Daily, None, &fewer_days), "no day stated");
    for unit in [PayUnit::Monthly, PayUnit::Annual] {
        assert!(!goes_on(unit, day, &fewer_days));
        assert!(!goes_on(unit, day, &shorter_days));
    }
    let mandate = |t: &mut ContractTerms| t.kind = ContractKind::ExecutiveMandate;
    assert!(!goes_on(PayUnit::Hourly, day, &mandate));
}
