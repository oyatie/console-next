// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run keeps its people until its amounts are approved.
use super::*;

impl World {
    /// Every payroll `employee` waits for: its month, its day, and whether it needs no wage.
    async fn waits(&self, employee: Uuid) -> Vec<(Date, Date, bool)> {
        let next = self.next(self.admin).await.into_iter();
        next.filter(|next| next.employee_id == employee)
            .map(|next| (next.month, next.pay_on, next.has_wage))
            .collect()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_already_made_keeps_its_own_dates_and_a_paid_one_is_behind_us(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let run = w
        .run(&pool, date!(2026 - 10 - 01), date!(2026 - 11 - 20))
        .await;
    let october = Some((
        date!(2026 - 10 - 01),
        Some(date!(2026 - 11 - 12)),
        date!(2026 - 11 - 20),
    ));
    assert_eq!(w.of(working).await, october);
    for paid in ["PAID", "ISSUED"] {
        w.set_status(&pool, run, paid).await;
        assert_eq!(w.month_of(working).await, Some(date!(2026 - 11 - 01)));
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payday_that_passed_is_still_the_persons_own_until_its_run_is_approved(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let joined_after = w.hire(&pool, 1, date!(2026 - 11 - 02), None).await[0];
    let yesterday = date!(2026 - 11 - 09);
    let run = w.run(&pool, date!(2026 - 10 - 01), yesterday).await;
    for open in ["READY_FOR_REVIEW", "CALCULATED", "SUBMITTED", "REJECTED"] {
        w.set_status(&pool, run, open).await;
        let (month, _, pay_on) = w.of(working).await.unwrap();
        assert_eq!(
            (month, pay_on),
            (date!(2026 - 10 - 01), yesterday),
            "{open}"
        );
    }
    // Its amounts are fixed and its day has passed, whether or not anyone marks it paid.
    for approved in ["APPROVED", "DISBURSEMENT_SCHEDULED"] {
        w.set_status(&pool, run, approved).await;
        assert_eq!(
            w.month_of(working).await,
            Some(date!(2026 - 11 - 01)),
            "{approved}"
        );
    }
    assert_eq!(w.month_of(joined_after).await, Some(date!(2026 - 11 - 01)));

    // A voided run pays nobody: the month is the group's own payday again, until another run takes its place.
    w.set_status(&pool, run, "VOID").await;
    let (month, _, pay_on) = w.of(working).await.unwrap();
    assert_eq!(
        (month, pay_on),
        (date!(2026 - 10 - 01), date!(2026 - 11 - 25))
    );
    let replacement = w
        .run(&pool, date!(2026 - 10 - 01), date!(2026 - 11 - 06))
        .await;
    assert_eq!(w.of(working).await.unwrap().2, date!(2026 - 11 - 06));
    w.set_status(&pool, replacement, "PAID").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 11 - 01)));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_old_run_nobody_marked_paid_is_behind_us_once_a_later_one_is_paid(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let april = w
        .run(&pool, date!(2026 - 04 - 01), date!(2026 - 05 - 25))
        .await;
    let september = w
        .run(&pool, date!(2026 - 09 - 01), date!(2026 - 10 - 23))
        .await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 04 - 01)));
    w.set_status(&pool, september, "PAID").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 10 - 01)));
    w.set_status(&pool, april, "PAID").await;
    w.set_status(&pool, september, "SUBMITTED").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 09 - 01)));
}

/// Payrolls are paid elsewhere, so their runs stay approved here.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approved_run_asks_no_wage_and_an_account_only_until_its_payday(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let april = w
        .run(&pool, date!(2026 - 04 - 01), date!(2026 - 05 - 25))
        .await;
    assert_eq!(
        w.waits(working).await,
        [(date!(2026 - 04 - 01), date!(2026 - 05 - 25), false)]
    );
    w.set_status(&pool, april, "APPROVED").await;
    let october = (date!(2026 - 10 - 01), date!(2026 - 11 - 25));
    assert_eq!(
        w.waits(working).await,
        [(october.0, october.1, false)],
        "April's amounts no longer change"
    );

    let run = w.run(&pool, october.0, october.1).await;
    w.set_status(&pool, run, "APPROVED").await;
    let november = (date!(2026 - 11 - 01), date!(2026 - 12 - 24), false);
    assert_eq!(
        w.waits(working).await,
        [(october.0, october.1, true), november],
        "the transfer file still reads the salary account"
    );
    w.set_status(&pool, run, "PAID").await;
    assert_eq!(w.waits(working).await, [november]);
}
