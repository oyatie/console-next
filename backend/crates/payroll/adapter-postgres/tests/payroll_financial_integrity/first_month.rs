// SPDX-License-Identifier: LicenseRef-Proprietary
//! The month somebody starts in: which run charges it, and the pension they may ask to pay for it.
use super::overtime_question_open::Desk;
use super::pension_answers_last::move_to_december;
use super::pension_not_insured::{calculate, dates, question};
use super::premiums_by_date::{OWED, left, taken};
use sqlx::PgPool;
use uuid::Uuid;

async fn pay_on(desk: &Desk, run: Uuid, named: &str, paid: &str) {
    sqlx::query("UPDATE payroll_draft_runs SET attribution_month = $2::text::date, pay_date = $3::text::date WHERE id = $1")
        .bind(run)
        .bind(named)
        .bind(paid)
        .execute(&desk.owner)
        .await
        .unwrap();
}

/// December's work is paid on 10 January by a run named after January, and its premiums are still December's: hired on
/// 15 December, somebody owes none of them and starts with January's; hired on the 1st, they owe both months.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_charges_the_month_it_is_for_and_not_the_one_it_is_paid_in(pool: PgPool) {
    let (desk, december) = Desk::new(&pool).await;
    move_to_december(&desk, december).await;
    let january = desk.next(december, desk.employee).await;
    pay_on(&desk, january, "2027-02-01", "2027-02-10").await;
    pay_on(&desk, december, "2027-01-01", "2027-01-10").await;
    for (revision, (hired, owes_december)) in
        (0..).zip([("2026-12-15", false), ("2026-12-01", true)])
    {
        dates(&pool, desk.employee, None, Some(hired)).await;
        for (run, owed) in [(december, owes_december), (january, true)] {
            calculate(&desk, run, revision, None).await;
            let (won, pension, health) = taken(&desk, run).await;
            let premiums: Vec<bool> = won.iter().map(|won| *won > 0).collect();
            assert_eq!(premiums, [owed, owed, owed, true], "{hired}: {won:?}");
            let next = (!owed).then(|| "NEXT_MONTH".to_owned());
            assert_eq!((pension, health), (next.clone(), next), "{hired}");
        }
    }
}

/// Asked for, the pension of the month somebody starts in is taken by this and every later calculation until they take
/// it back; health insurance starts with the next month all the same.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_may_ask_to_pay_the_pension_of_the_month_they_start_in(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let [pension, health, care, ei] = OWED;
    let next = || Some("NEXT_MONTH".to_owned());
    dates(&pool, desk.employee, None, Some("2026-06-15")).await;
    for (revision, (wished, won, because)) in (0..).zip([
        (true, pension, None),
        (false, 0, next()),
        (true, pension, None),
    ]) {
        assert_eq!(desk.wish(run, desk.employee, wished).await, Ok(()));
        for calculation in 0..2 {
            calculate(&desk, run, 2 * revision + calculation, None).await;
            let paid = taken(&desk, run).await;
            assert_eq!(paid, ([won, 0, 0, ei], because.clone(), next()), "{wished}");
        }
    }
    // Gone before the last day of a month begun on its 1st, they owe health insurance and may ask for the pension.
    dates(&pool, desk.employee, None, Some("2026-06-01")).await;
    left(&desk, Some("2026-06-29")).await;
    calculate(&desk, run, 6, None).await;
    assert_eq!(
        taken(&desk, run).await,
        ([pension, health, care, ei], None, None)
    );

    // A base of 0 says otherwise, so the run asks.
    calculate(&desk, run, 7, Some(0)).await;
    assert_eq!(taken(&desk, run).await.0[0], 0);
    assert!(question(&desk, run).await.is_some());

    // Over 60 a stated base insures, not the wish.
    dates(&pool, desk.employee, Some("1960-01-01"), None).await;
    calculate(&desk, run, 8, None).await;
    assert_eq!(taken(&desk, run).await.1.as_deref(), Some("OVER_60"));
    assert!(desk.wish(run, Uuid::new_v4(), true).await.is_err());
}
