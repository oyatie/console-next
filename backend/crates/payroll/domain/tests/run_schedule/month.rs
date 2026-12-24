// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which months a run can be made for, and in what order.
use super::*;
use console_kernel_core::KernelError;
use console_payroll_domain::pay_groups::run_schedule::{
    next_attribution_month, upcoming_schedules,
};

/// New Year 2027 falls on a Friday: nobody pays from the last day of 2026 to the first Sunday of 2027.
fn open_at_new_year(day: Date) -> Result<bool, KernelError> {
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
fn upcoming_payrolls_are_the_runs_still_to_make_and_stop_with_the_calendar() {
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
