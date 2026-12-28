// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the dates on file take from the month's premiums, without a question.
use super::overtime_question_open::Desk;
use super::pension_not_insured::{calculate, dates, pension, question};
use sqlx::PgPool;
use uuid::Uuid;

const PAY: i64 = 3_200_000;

/// Why the run takes no premium of this kind from the desk's person, if a date says so.
async fn because(desk: &Desk, run: Uuid, code: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT d->>'none_because' FROM payroll_current_line_calculations c, jsonb_array_elements(c.deductions) d \
         WHERE c.run_id = $1 AND d->>'code' = $2",
    )
    .bind(run)
    .bind(code)
    .fetch_one(&desk.owner)
    .await
    .unwrap()
}

/// The month of the 60th birthday is the last one insured. From the next one on only a base above 0, by which somebody
/// goes on of their own will, takes a pension: 4.75 percent of 3,200,000 won, rated on the pay without one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nothing_is_taken_for_the_pension_after_sixty(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    for (revision, (born, base, taken)) in (0..).zip([
        ("1966-05-31", None, 0),
        ("1966-05-31", Some(0), 0),
        ("1966-05-31", Some(PAY), 152_000),
        ("1966-06-01", None, 152_000),
    ]) {
        dates(&pool, desk.employee, Some(born), None).await;
        calculate(&desk, run, revision, base).await;
        assert_eq!(pension(&desk, run).await, taken, "{born} {base:?}");
        let said = because(&desk, run, "NATIONAL_PENSION").await;
        assert_eq!(said.as_deref(), (taken == 0).then_some("OVER_60"));
        assert!(question(&desk, run).await.is_none());
    }
}

/// Hired after the 1st, or over 60, nobody is asked why the pay states a base of 0, and the line shows it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_asks_what_a_date_on_file_says(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    for (revision, (born, hired, said)) in (0..).zip([
        ("1966-05-31", "2025-01-01", Some("OVER_60")),
        ("1966-06-01", "2025-01-01", None),
        ("1966-06-01", "2026-06-02", Some("NEXT_MONTH")),
        ("1966-06-01", "2026-06-01", None),
    ]) {
        dates(&pool, desk.employee, Some(born), Some(hired)).await;
        calculate(&desk, run, revision, Some(0)).await;
        assert_eq!(
            question(&desk, run).await.is_none(),
            said.is_some(),
            "{born} {hired}"
        );
        let because = because(&desk, run, "NATIONAL_PENSION").await;
        assert_eq!(because.as_deref(), said, "{born} {hired}");
    }
}
