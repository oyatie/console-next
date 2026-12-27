// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody whose pension base is stated as 0 pays no pension, and the run asks once why.
use super::overtime_question_open::{Desk, pay};
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

/// The pension of the lowest base until June, 400,000 won: 9.5 percent, half of it.
const OF_THE_LOWEST_BASE: i64 = 19_000;

async fn state(desk: &Desk, run: Uuid, who: Uuid, revision: i32, base: Option<i64>) {
    let mut row = pay(who, revision, 0, false);
    row.payroll.pension_standard_monthly_income_won = base;
    desk.record(run, row).await;
}

async fn calculate(desk: &Desk, run: Uuid, revision: i32, base: Option<i64>) {
    state(desk, run, desk.employee, revision, base).await;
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

/// Whom the run asks about and has no answer for: each name with its question.
async fn open(desk: &Desk, run: Uuid) -> HashMap<String, Uuid> {
    sqlx::query_as(
        "SELECT employee_display_name, id FROM payroll_run_exceptions \
         WHERE run_id = $1 AND detail->'pension_not_insured' = 'true' AND status = 'OPEN'",
    )
    .bind(run)
    .fetch_all(&desk.owner)
    .await
    .unwrap()
    .into_iter()
    .collect()
}

/// The next month's run with the same people on it, each of them on a base of 0 again.
async fn next_month(desk: &Desk, run: Uuid, people: &[(&'static str, Uuid)]) -> Uuid {
    let next = desk.next(run, desk.employee).await;
    state(desk, next, desk.employee, 0, Some(2_950_000)).await;
    for (name, who) in people {
        desk.place(next, *who, name).await;
        state(desk, next, *who, 0, Some(0)).await;
    }
    desk.calculate(next).await;
    next
}

/// A run of these people on a base of 0, beside the desk's own person who is insured.
async fn uninsured(desk: &Desk, run: Uuid, names: &[&'static str]) -> Vec<(&'static str, Uuid)> {
    state(desk, run, desk.employee, 0, Some(2_950_000)).await;
    let mut people = Vec::new();
    for name in names {
        let who = desk.join(run, name).await;
        state(desk, run, who, 0, Some(0)).await;
        people.push((*name, who));
    }
    people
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

    for (revision, base) in [(2, Some(0)), (4, Some(2_950_000)), (5, Some(0))] {
        calculate(&desk, run, revision, base).await;
        let Some((id, status, reason)) = question(&desk, run).await else {
            assert_ne!(base, Some(0));
            continue;
        };
        // The answer to an earlier 0 does not hold for one typed after an amount.
        assert_eq!((status.as_str(), reason), ("OPEN", None), "{revision}");
        assert_eq!(desk.resolve(run, id, "CONFIRM", "OPTED_OUT").await, Ok(()));
        // The same pay once more does not ask again.
        if revision == 2 {
            calculate(&desk, run, 3, Some(0)).await;
        }
        let (_, status, reason) = question(&desk, run).await.unwrap();
        assert_eq!(
            (status.as_str(), reason.as_deref()),
            ("CONFIRMED", Some("OPTED_OUT"))
        );
    }
    assert_eq!(desk.submit(run).await, Ok(()));

    // Nor does the month after, unless an amount was stated there in between.
    let next = desk.next(run, desk.employee).await;
    calculate(&desk, next, 0, Some(0)).await;
    assert_eq!(pension(&desk, next).await, 0);
    assert!(question(&desk, next).await.is_none());
    calculate(&desk, next, 1, Some(2_950_000)).await;
    calculate(&desk, next, 2, Some(0)).await;
    assert_eq!(question(&desk, next).await.unwrap().1, "OPEN");
}

/// What a month can change is asked again the next month; the rest is said once.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_holds_as_long_as_its_reason_can(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let reasons = [
        ("OVER_60", true),
        ("PUBLIC_PENSION", true),
        ("FOREIGN", true),
        ("OPTED_OUT", true),
        ("NEXT_MONTH", false),
        // No leave is on file.
        ("LEAVE", false),
        ("UNDER_A_MONTH", false),
    ];
    let people = uninsured(&desk, run, &reasons.map(|(reason, _)| reason)).await;
    desk.calculate(run).await;
    let asked = open(&desk, run).await;
    for (reason, _) in reasons {
        assert_eq!(
            desk.resolve(run, asked[reason], "CONFIRM", reason).await,
            Ok(()),
            "{reason}"
        );
    }
    let next = next_month(&desk, run, &people).await;
    let asked = open(&desk, next).await;
    for (reason, holds) in reasons {
        assert_eq!(asked.contains_key(reason), !holds, "{reason}");
    }

    // Less than a month cannot be said of two months, unless somebody was hired anew.
    let (_, short) = people[6];
    let refused = desk
        .resolve(next, asked["UNDER_A_MONTH"], "CONFIRM", "UNDER_A_MONTH")
        .await
        .unwrap_err();
    assert!(
        refused.ends_with("the month before already: UNDER_A_MONTH"),
        "{refused}"
    );
    dates(&pool, short, None, Some("2026-07-01")).await;
    assert_eq!(
        desk.resolve(next, asked["UNDER_A_MONTH"], "CONFIRM", "UNDER_A_MONTH")
            .await,
        Ok(())
    );
}

/// A leave holds while one on file covers the whole month: here June was answered, and July is asked or not.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leave_holds_while_the_record_shows_one_for_the_whole_month(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let leaves = [
        ("Open", "2026-06-10", None, None, true),
        ("August", "2026-06-10", Some("2026-08-01"), None, true),
        ("July", "2026-06-10", Some("2026-07-31"), None, false),
        ("Back", "2026-06-10", None, Some("2026-07-15"), false),
        ("Late", "2026-07-02", None, None, false),
    ];
    let people = uninsured(&desk, run, &leaves.map(|(name, ..)| name)).await;
    for ((_, from, planned, back, _), (_, who)) in leaves.into_iter().zip(&people) {
        for (kind, status, day) in [
            ("LEAVE_OF_ABSENCE", "ON_LEAVE", Some(from)),
            ("RETURN_FROM_LEAVE", "ACTIVE", back),
        ] {
            let Some(day) = day else { continue };
            sqlx::query(
                "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, to_status, effective_date, \
                   leave_type, expected_return_date, comment, created_by, state) \
                 SELECT e.org_id, e.id, $2, $3, $4, CASE $3 WHEN 'ON_LEAVE' THEN 'PERSONAL' END, \
                   CASE $3 WHEN 'ON_LEAVE' THEN $5::text::date END, 'seed', u.id, 'APPLIED' \
                 FROM employees e JOIN users u ON u.org_id = e.org_id WHERE e.id = $1 LIMIT 1",
            )
            .bind(who)
            .bind(kind)
            .bind(status)
            .bind(day)
            .bind(planned)
            .execute(&pool)
            .await
            .unwrap();
        }
    }
    desk.calculate(run).await;
    let ids = open(&desk, run).await.into_values().collect();
    assert_eq!(desk.resolve_all(run, ids, "CONFIRM", "LEAVE").await, Ok(()));
    let next = next_month(&desk, run, &people).await;
    let asked = open(&desk, next).await;
    for (name, .., holds) in leaves {
        assert_eq!(asked.contains_key(name), !holds, "{name}");
    }
}

async fn dates(pool: &PgPool, who: Uuid, born: Option<&str>, hired: Option<&str>) {
    sqlx::query(
        "UPDATE employees SET birth_date = COALESCE($2::text::date, birth_date), \
           hire_on = COALESCE($3::text::date, hire_on) WHERE id = $1",
    )
    .bind(who)
    .bind(born)
    .bind(hired)
    .execute(pool)
    .await
    .unwrap();
}

/// Somebody under 18 may stay out until their birthday, which the record knows.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_own_wish_ends_when_somebody_turns_eighteen(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let born = [
        ("July", "2008-07-31", false),
        ("August", "2008-08-01", true),
    ];
    let people = uninsured(&desk, run, &born.map(|(name, ..)| name)).await;
    for ((_, day, _), (_, who)) in born.into_iter().zip(&people) {
        dates(&pool, *who, Some(day), None).await;
    }
    desk.calculate(run).await;
    let ids = open(&desk, run).await.into_values().collect();
    assert_eq!(
        desk.resolve_all(run, ids, "CONFIRM", "OPTED_OUT").await,
        Ok(())
    );
    let next = next_month(&desk, run, &people).await;
    let asked = open(&desk, next).await;
    for (name, _, holds) in born {
        assert_eq!(asked.contains_key(name), !holds, "{name}");
    }
}

/// From 2,200,000 won a month, without what is not taxed, short hours are insured all the same.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn short_hours_are_refused_for_an_income_that_is_insured(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let pays = [
        ("At", 2_200_000, 0),
        ("Below", 2_199_999, 0),
        ("Meals", 2_199_999, 200_000),
    ];
    let people = uninsured(&desk, run, &pays.map(|(name, ..)| name)).await;
    for ((_, taxable, meals), (_, who)) in pays.into_iter().zip(&people) {
        let mut row = pay(*who, 1, 0, false);
        row.payroll.monthly_gross_pay_won = Some(taxable + meals);
        row.payroll.base_pay_won = Some(taxable);
        row.payroll.meal_allowance_won = Some(meals);
        row.payroll.taxable_won = Some(taxable);
        row.payroll.pension_standard_monthly_income_won = Some(0);
        desk.record(run, row).await;
    }
    desk.calculate(run).await;
    let mut asked = open(&desk, run).await;
    let all = asked.values().copied().collect();
    let refused = desk
        .resolve_all(run, all, "CONFIRM", "SHORT_HOURS")
        .await
        .unwrap_err();
    assert!(
        refused.ends_with("however short the hours: At"),
        "{refused}"
    );
    asked.remove("At");
    let rest = asked.into_values().collect();
    assert_eq!(
        desk.resolve_all(run, rest, "CONFIRM", "SHORT_HOURS").await,
        Ok(())
    );
}

/// A date on file says it by itself, and the line shows it: from the month after the 60th birthday on, and in the
/// month somebody was hired in after its 1st.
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
        let because: Option<String> = sqlx::query_scalar(
            "SELECT d->>'none_because' FROM payroll_current_line_calculations c, jsonb_array_elements(c.deductions) d \
             WHERE c.run_id = $1 AND d->>'code' = 'NATIONAL_PENSION'",
        )
        .bind(run)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(because.as_deref(), said, "{born} {hired}");
    }
}
