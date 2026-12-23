// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run keeps its people until it is paid.
use super::*;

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
async fn a_payday_that_passed_is_still_the_persons_own_until_its_run_is_paid(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let joined_after = w.hire(&pool, 1, date!(2026 - 11 - 02), None).await[0];
    let yesterday = date!(2026 - 11 - 09);
    let run = w.run(&pool, date!(2026 - 10 - 01), yesterday).await;
    for unpaid in ["READY_FOR_REVIEW", "APPROVED", "DISBURSEMENT_SCHEDULED"] {
        w.set_status(&pool, run, unpaid).await;
        let (month, _, pay_on) = w.of(working).await.unwrap();
        assert_eq!(
            (month, pay_on),
            (date!(2026 - 10 - 01), yesterday),
            "{unpaid}"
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
    w.set_status(&pool, september, "APPROVED").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 09 - 01)));
}
