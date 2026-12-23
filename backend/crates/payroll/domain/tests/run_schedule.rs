// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use console_payroll_domain::pay_groups::{
    run_schedule::{derive_schedule, next_attribution_month},
    *,
};
use time::{Date, Month, macros::date};

fn period(start_day: PeriodStart, month_offset: i8) -> PeriodRule {
    PeriodRule {
        start_day,
        month_offset,
    }
}

#[test]
fn each_pay_day_and_month_offset_clamps_across_leap_year_and_year_end() {
    for (month, expected) in [
        (date!(2026 - 02 - 01), date!(2026 - 02 - 28)),
        (date!(2028 - 02 - 01), date!(2028 - 02 - 29)),
        (date!(2026 - 12 - 01), date!(2026 - 12 - 31)),
    ] {
        for day in [PayDay::Day(31), PayDay::LastDay] {
            for offset in [0, 1] {
                let attribution = if offset == 1 {
                    month.previous_day().unwrap().replace_day(1).unwrap()
                } else {
                    month
                };
                let result = derive_schedule(
                    attribution,
                    PayDateRule {
                        day,
                        month_offset: offset,
                        non_business_day: NonBusinessDay::Next,
                    },
                    period(PeriodStart::First, 0),
                    period(PeriodStart::Day(16), -1),
                    |_| Ok(true),
                )
                .unwrap();
                assert_eq!(result.pay_date, expected);
                assert_eq!(
                    result.pay_date_clamped,
                    day == PayDay::Day(31) && expected.day() < 31
                );
                assert_eq!(result.base_start, attribution);
                assert_eq!(result.base_end, month_end(attribution));
                assert_eq!(result.variable_start.day(), 16);
                assert_eq!(result.variable_end, attribution.replace_day(15).unwrap());
            }
        }
    }
}

fn month_end(month: Date) -> Date {
    let (year, next) = if month.month() == Month::December {
        (month.year() + 1, Month::January)
    } else {
        (month.year(), month.month().next())
    };
    Date::from_calendar_date(year, next, 1)
        .unwrap()
        .previous_day()
        .unwrap()
}

/// New Year 2027 falls on a Friday: nobody pays from the last day of 2026 to the first Sunday of 2027.
fn open_at_new_year(day: Date) -> Result<bool, console_kernel_core::KernelError> {
    Ok(!(date!(2026 - 12 - 31)..=date!(2027 - 01 - 03)).contains(&day))
}

#[test]
fn the_next_run_is_for_the_month_paid_this_month_even_late() {
    use NonBusinessDay::{Next, Previous};
    let (october, november, december, january) = (
        date!(2026 - 10 - 01),
        date!(2026 - 11 - 01),
        date!(2026 - 12 - 01),
        date!(2027 - 01 - 01),
    );
    for (day, month_offset, non_business_day, cases) in [
        // Paid on the 23rd of its own month: before it, on it, after it, and in the new year.
        (
            PayDay::Day(23),
            0,
            Previous,
            [
                (date!(2026 - 12 - 22), december),
                (date!(2026 - 12 - 23), december),
                (date!(2026 - 12 - 24), december),
                (date!(2027 - 01 - 02), january),
            ],
        ),
        // Paid on the 28th of the month after it.
        (
            PayDay::Day(28),
            1,
            Previous,
            [
                (date!(2026 - 11 - 30), october),
                (date!(2026 - 12 - 28), november),
                (date!(2026 - 12 - 29), november),
                (date!(2027 - 01 - 02), december),
            ],
        ),
        // The last day of December, moved to 4 January, keeps December until January is over.
        (
            PayDay::LastDay,
            0,
            Next,
            [
                (date!(2026 - 12 - 31), december),
                (date!(2027 - 01 - 02), december),
                (date!(2027 - 01 - 05), december),
                (date!(2027 - 02 - 01), date!(2027 - 02 - 01)),
            ],
        ),
        // 1 January, moved back to 30 December, can still be made in January.
        (
            PayDay::Day(1),
            1,
            Previous,
            [
                (date!(2026 - 11 - 30), october),
                (date!(2026 - 12 - 30), november),
                (date!(2027 - 01 - 02), december),
                (date!(2027 - 01 - 31), december),
            ],
        ),
    ] {
        let pay = PayDateRule {
            day,
            month_offset,
            non_business_day,
        };
        for (today, month) in cases {
            assert_eq!(
                next_attribution_month(today, pay, &[], open_at_new_year).unwrap(),
                month,
                "{pay:?} on {today}"
            );
        }
        // Months with a run are passed over, one kind of run at a time.
        assert_eq!(
            next_attribution_month(
                date!(2026 - 11 - 19),
                pay,
                &[october, november, january],
                open_at_new_year
            )
            .unwrap(),
            december
        );
    }
}

#[test]
fn adjustments_use_the_supplied_calendar_in_both_directions_including_year_crossing() {
    for (direction, expected) in [
        (NonBusinessDay::Previous, date!(2026 - 12 - 31)),
        (NonBusinessDay::Next, date!(2027 - 01 - 04)),
    ] {
        let result = derive_schedule(
            date!(2026 - 12 - 01),
            PayDateRule {
                day: PayDay::Day(1),
                month_offset: 1,
                non_business_day: direction,
            },
            period(PeriodStart::First, 0),
            period(PeriodStart::First, 0),
            |day| {
                Ok(![
                    date!(2027 - 01 - 01),
                    date!(2027 - 01 - 02),
                    date!(2027 - 01 - 03),
                ]
                .contains(&day))
            },
        )
        .unwrap();
        assert_eq!(result.pay_date, expected);
    }
}

#[test]
fn every_period_rule_starts_on_the_named_day_and_ends_before_the_next_start() {
    for start_day in [
        PeriodStart::First,
        PeriodStart::Day(1),
        PeriodStart::Day(16),
        PeriodStart::Day(28),
    ] {
        for offset in [-1, 0] {
            let result = derive_schedule(
                date!(2028 - 03 - 01),
                PayDateRule {
                    day: PayDay::Day(15),
                    month_offset: 0,
                    non_business_day: NonBusinessDay::Previous,
                },
                period(start_day, offset),
                period(start_day, offset),
                |_| Ok(true),
            )
            .unwrap();
            let day = match start_day {
                PeriodStart::First => 1,
                PeriodStart::Day(day) => day,
            };
            assert_eq!(
                result.base_start,
                Date::from_calendar_date(
                    2028,
                    if offset == -1 {
                        Month::February
                    } else {
                        Month::March
                    },
                    day
                )
                .unwrap()
            );
            assert_eq!(result.base_end.next_day().unwrap().day(), day);
            assert_eq!(
                (result.variable_start, result.variable_end),
                (result.base_start, result.base_end)
            );
        }
    }
}

#[test]
fn calendar_errors_and_invalid_rules_are_never_defaulted() {
    let pay = PayDateRule {
        day: PayDay::LastDay,
        month_offset: 0,
        non_business_day: NonBusinessDay::Next,
    };
    let base = period(PeriodStart::First, 0);
    let error = derive_schedule(date!(2026 - 11 - 01), pay, base, base, |_| {
        Err(
            console_kernel_core::KernelError::unavailable("missing calendar")
                .with_code("holiday_calendar_missing"),
        )
    })
    .unwrap_err();
    assert_eq!(error.code, Some("holiday_calendar_missing"));
    assert!(derive_schedule(date!(2026 - 11 - 02), pay, base, base, |_| Ok(true)).is_err());
    assert!(
        derive_schedule(
            date!(2026 - 11 - 01),
            PayDateRule {
                month_offset: 2,
                ..pay
            },
            base,
            base,
            |_| Ok(true)
        )
        .is_err()
    );
    assert!(
        derive_schedule(
            date!(2026 - 11 - 01),
            pay,
            period(PeriodStart::Day(29), 0),
            base,
            |_| Ok(true)
        )
        .is_err()
    );
    assert!(
        derive_schedule(
            date!(2026 - 11 - 01),
            pay,
            base,
            period(PeriodStart::First, -2),
            |_| Ok(true)
        )
        .is_err()
    );
}

#[test]
fn exit_payday_follows_the_final_base_period_and_company_business_calendar() {
    use console_payroll_domain::pay_groups::run_schedule::exit_regular_pay_date;
    // Payroll attributes Nov 16 – Dec 15 to December, and pays on Dec 18.
    let pay = PayDateRule {
        day: PayDay::Day(18),
        month_offset: 0,
        non_business_day: NonBusinessDay::Previous,
    };
    let base = period(PeriodStart::Day(16), -1);
    let friday = date!(2026 - 12 - 18);
    assert_eq!(
        exit_regular_pay_date(date!(2026 - 12 - 14), pay, base, |day| Ok(day != friday)).unwrap(),
        date!(2026 - 12 - 17)
    );
    assert_eq!(
        exit_regular_pay_date(date!(2026 - 12 - 16), pay, base, |_| Ok(true)).unwrap(),
        date!(2027 - 01 - 18)
    );
    // Advance payroll was already paid when the worker left; use the next cycle.
    assert_eq!(
        exit_regular_pay_date(
            date!(2026 - 11 - 18),
            pay,
            period(PeriodStart::First, 0),
            |_| Ok(true)
        )
        .unwrap(),
        date!(2026 - 12 - 18)
    );
}

#[test]
fn upcoming_payrolls_are_the_runs_still_to_make_and_stop_with_the_calendar() {
    use console_kernel_core::KernelError;
    use console_payroll_domain::pay_groups::run_schedule::upcoming_schedules;
    let pay = PayDateRule {
        day: PayDay::Day(25),
        month_offset: 1,
        non_business_day: NonBusinessDay::Previous,
    };
    let base = period(PeriodStart::First, 0);
    let christmas = date!(2026 - 12 - 25);
    let calendar = |day: Date| {
        if day.year() > 2026 {
            return Err(KernelError::unavailable("no calendar for the year")
                .with_code("holiday_calendar_missing"));
        }
        Ok(day != christmas)
    };
    let paydays = |today, made: &[Date]| {
        upcoming_schedules(today, pay, base, base, made, 12, calendar)
            .unwrap()
            .into_iter()
            .map(|(month, run)| (month, run.pay_date))
            .collect::<Vec<_>>()
    };
    let october = (date!(2026 - 10 - 01), date!(2026 - 11 - 25));
    let november = (date!(2026 - 11 - 01), date!(2026 - 12 - 24));
    assert_eq!(paydays(date!(2026 - 11 - 26), &[]), [october, november]);
    assert_eq!(paydays(date!(2026 - 11 - 26), &[october.0]), [november]);
    assert_eq!(paydays(date!(2026 - 11 - 26), &[november.0]), [october]);
    assert_eq!(paydays(date!(2026 - 12 - 25), &[november.0]), []);
    assert!(
        upcoming_schedules(date!(2026 - 11 - 25), pay, base, base, &[], 12, |_| Err(
            KernelError::internal("a broken calendar is not a missing one")
        ))
        .is_err()
    );
}
