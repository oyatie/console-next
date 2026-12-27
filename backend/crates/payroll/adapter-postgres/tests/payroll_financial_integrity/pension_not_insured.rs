// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody whose pension base is stated as 0 pays no pension, and the run asks once why.
use super::overtime_question_open::{Desk, pay};
use sqlx::PgPool;
use uuid::Uuid;

/// The pension of a base of 410,000 won: 9.5 percent, half of it, without its last won.
const OF_THE_LOWEST_BASE: i64 = 19_470;

async fn calculate(desk: &Desk, run: Uuid, revision: i32, base: Option<i64>) {
    let mut row = pay(desk.employee, revision, 0, false);
    row.payroll.pension_standard_monthly_income_won = base;
    desk.record(run, row).await;
    desk.calculate(run).await;
}

/// What the last calculation takes for the pension.
async fn pension(desk: &Desk, run: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT COALESCE(sum((d->>'amount_won')::bigint), 0)::bigint FROM payroll_current_line_calculations c, \
           jsonb_array_elements(c.deductions) d WHERE c.run_id = $1 AND d->>'code' = 'NATIONAL_PENSION'",
    )
    .bind(run)
    .fetch_one(&desk.owner)
    .await
    .unwrap()
}

/// The question why no pension is taken, while it counts: its id, status and answer.
async fn question(desk: &Desk, run: Uuid) -> Option<(Uuid, String, Option<String>)> {
    sqlx::query_as(
        "SELECT id, status, resolved_reason FROM payroll_run_exceptions \
         WHERE run_id = $1 AND detail->'pension_not_insured' = 'true'",
    )
    .bind(run)
    .fetch_optional(&desk.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_base_of_zero_takes_no_pension_and_waits_for_the_reason(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    calculate(&desk, run, 0, Some(0)).await;
    assert_eq!(pension(&desk, run).await, 0);
    let (id, status, _) = question(&desk, run).await.unwrap();
    assert_eq!(status, "OPEN");
    assert!(desk.submit(run).await.is_err());
    // No reason of the list, and nothing that a later month could settle.
    for (action, reason) in [("CONFIRM", "Agreed"), ("HOLD", "OVER_60")] {
        let refused = desk.resolve(run, id, action, reason).await.unwrap_err();
        assert!(refused.contains("say why no pension is taken"), "{refused}");
    }

    // A small base keeps the lowest legal one, and its correction leaves nothing to answer.
    calculate(&desk, run, 1, Some(1)).await;
    assert_eq!(pension(&desk, run).await, OF_THE_LOWEST_BASE);
    assert!(question(&desk, run).await.is_none());

    calculate(&desk, run, 2, Some(0)).await;
    let (id, status, _) = question(&desk, run).await.unwrap();
    assert_eq!(status, "OPEN");
    assert_eq!(desk.resolve(run, id, "CONFIRM", "OPTED_OUT").await, Ok(()));
    // The same pay once more does not ask again.
    calculate(&desk, run, 3, Some(0)).await;
    let (_, status, reason) = question(&desk, run).await.unwrap();
    assert_eq!(
        (status.as_str(), reason.as_deref()),
        ("CONFIRMED", Some("OPTED_OUT"))
    );
    assert_eq!(desk.submit(run).await, Ok(()));

    // Nor does the month after.
    let next = desk.next(run, desk.employee).await;
    calculate(&desk, next, 0, Some(0)).await;
    assert_eq!(pension(&desk, next).await, 0);
    assert!(question(&desk, next).await.is_none());
}

/// An answer for one month only, and somebody who was insured in between, are asked again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_ends_with_its_month_or_with_a_base(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    calculate(&desk, run, 0, Some(0)).await;
    let (id, ..) = question(&desk, run).await.unwrap();
    assert_eq!(desk.resolve(run, id, "CONFIRM", "NEXT_MONTH").await, Ok(()));
    let next = desk.next(run, desk.employee).await;
    calculate(&desk, next, 0, Some(0)).await;
    let asked = question(&desk, next).await.map(|(_, status, _)| status);
    assert_eq!(asked.as_deref(), Some("OPEN"));

    // An answer that lasts holds until somebody states a base.
    let (id, ..) = question(&desk, next).await.unwrap();
    assert_eq!(desk.resolve(next, id, "CONFIRM", "LEAVE").await, Ok(()));
    let insured = desk.next(next, desk.employee).await;
    calculate(&desk, insured, 0, Some(0)).await;
    assert!(question(&desk, insured).await.is_none());
    calculate(&desk, insured, 1, Some(2_950_000)).await;
    let last = desk.next(insured, desk.employee).await;
    calculate(&desk, last, 0, Some(0)).await;
    assert!(question(&desk, last).await.is_some());
}

/// The birth date on file says why somebody is not insured from the month after their 60th birthday.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_asks_about_somebody_over_sixty(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    for (revision, (born, asked)) in (0..).zip([("1966-05-31", false), ("1966-06-01", true)]) {
        sqlx::query("UPDATE employees SET birth_date = $2::text::date WHERE id = $1")
            .bind(desk.employee)
            .bind(born)
            .execute(&pool)
            .await
            .unwrap();
        calculate(&desk, run, revision, Some(0)).await;
        assert_eq!(question(&desk, run).await.is_some(), asked, "{born}");
    }
}
