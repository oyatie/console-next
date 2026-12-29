// SPDX-License-Identifier: LicenseRef-Proprietary
//! How long an answer to why no pension is taken holds, and what the next run asks again.
use super::overtime_question_open::Desk;
use super::pension_not_insured::{dates, open, state, uninsured};
use sqlx::PgPool;
use uuid::Uuid;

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

async fn no_hire_date(pool: &PgPool, who: Uuid) {
    sqlx::query("UPDATE employees SET hire_date = NULL, hire_on = NULL WHERE id = $1")
        .bind(who)
        .execute(pool)
        .await
        .unwrap();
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
    let (_, short) = people[6];
    no_hire_date(&pool, short).await;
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

    // Less than a month is refused once the hire date says more, and without one for a second month.
    for hired in [Some("2026-07-01"), Some("2026-06-10"), None] {
        match hired {
            Some(day) => dates(&pool, short, None, Some(day)).await,
            None => no_hire_date(&pool, short).await,
        }
        let refused = desk
            .resolve(next, asked["UNDER_A_MONTH"], "CONFIRM", "UNDER_A_MONTH")
            .await
            .unwrap_err();
        assert!(
            refused.ends_with("for a month or longer: UNDER_A_MONTH"),
            "{hired:?} {refused}"
        );
    }
    dates(&pool, short, None, Some("2026-07-02")).await;
    assert_eq!(
        desk.resolve(next, asked["UNDER_A_MONTH"], "CONFIRM", "UNDER_A_MONTH")
            .await,
        Ok(())
    );
}

/// 60 or over is refused where the birth date says otherwise, not where it says the same but came after the question.
/// A date added later asks, once it says otherwise.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_birth_date_on_file_refuses_sixty_or_over(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let people = uninsured(
        &desk,
        run,
        &["At 45", "At 66", "Dated later", "Never dated"],
    )
    .await;
    dates(&pool, people[0].1, Some("1981-03-02"), None).await;
    desk.calculate(run).await;
    let mut asked = open(&desk, run).await;
    dates(&pool, people[1].1, Some("1960-01-10"), None).await;
    let all = asked.values().copied().collect();
    let refused = desk
        .resolve_all(run, all, "CONFIRM", "OVER_60")
        .await
        .unwrap_err();
    assert!(refused.ends_with("60th birthday: At 45"), "{refused}");
    let one = asked.remove("At 45").unwrap();
    assert_eq!(desk.resolve(run, one, "CONFIRM", "FOREIGN").await, Ok(()));
    let rest = asked.into_values().collect();
    assert_eq!(
        desk.resolve_all(run, rest, "CONFIRM", "OVER_60").await,
        Ok(())
    );

    dates(&pool, people[2].1, Some("1966-07-31"), None).await;
    let next = next_month(&desk, run, &people).await;
    let asked = open(&desk, next).await;
    assert_eq!(asked.keys().collect::<Vec<_>>(), ["Dated later"]);
    dates(&pool, people[2].1, Some("1966-06-30"), None).await;
    desk.calculate(next).await;
    assert!(open(&desk, next).await.is_empty());
}

/// A leave holds for the months it starts and ends in, unless it ends on the 1st: June was answered, and July is asked
/// or not.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leave_holds_while_the_record_shows_one(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let leaves = [
        ("Open", "2026-06-10", None, None, true),
        ("Second", "2026-06-10", Some("2026-07-02"), None, true),
        ("First", "2026-06-10", Some("2026-07-01"), None, false),
        ("Back", "2026-06-10", None, Some("2026-07-15"), true),
        ("Early", "2026-06-10", None, Some("2026-07-01"), false),
        ("Late", "2026-07-02", None, None, true),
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

/// Somebody under 18 may stay out until their birthday, which the record knows.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_own_wish_ends_when_somebody_turns_eighteen(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let born = [
        ("June", "2008-06-15", false),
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

pub async fn move_to_december(desk: &Desk, run: Uuid) {
    sqlx::query(
        "UPDATE payroll_draft_runs SET attribution_month = '2026-12-01', pay_date = '2026-12-24', period_start = '2026-12-01', \
           period_end = '2026-12-31', variable_period_start = '2026-12-01', variable_period_end = '2026-12-31' WHERE id = $1",
    )
    .bind(run)
    .execute(&desk.owner)
    .await
    .unwrap();
}

/// What may have changed unseen is asked in the first run of a year, with the answer of the year before; one press keeps
/// them all.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_that_may_have_changed_is_asked_once_a_year(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    move_to_december(&desk, run).await;
    let names = ["PUBLIC_PENSION", "FOREIGN", "OPTED_OUT", "OVER_60", "Minor"];
    let people = uninsured(&desk, run, &names).await;
    dates(&pool, people[4].1, Some("2010-03-02"), None).await;
    desk.calculate(run).await;
    let asked = open(&desk, run).await;
    for name in names {
        let reason = if name == "Minor" { "OPTED_OUT" } else { name };
        let answered = desk.resolve(run, asked[name], "CONFIRM", reason).await;
        assert_eq!(answered, Ok(()), "{name}");
    }
    let january = next_month(&desk, run, &people).await;
    let asked = open(&desk, january).await;
    let mut again: Vec<&str> = asked.keys().map(String::as_str).collect();
    again.sort_unstable();
    assert_eq!(again, ["FOREIGN", "OPTED_OUT", "PUBLIC_PENSION"]);
    let ids = asked.into_values().collect();
    assert_eq!(
        desk.resolve_all(january, ids, "CONFIRM", None).await,
        Ok(())
    );
    let kept: Vec<(String, String)> = sqlx::query_as(
        "SELECT employee_display_name, resolved_reason FROM payroll_run_exceptions WHERE run_id = $1 \
         AND detail->'pension_not_insured' = 'true' ORDER BY 1",
    )
    .bind(january)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().all(|(name, reason)| name == reason), "{kept:?}");
    let february = next_month(&desk, january, &people).await;
    assert!(open(&desk, february).await.is_empty());
}

/// Only the newest answer is offered again: another scheme that was followed by a leave in January is not.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_older_answer_is_not_offered_again(pool: PgPool) {
    let (desk, december) = Desk::new(&pool).await;
    move_to_december(&desk, december).await;
    let people = uninsured(&desk, december, &["Changed"]).await;
    desk.calculate(december).await;
    let mut run = december;
    for (reason, offered) in [
        ("PUBLIC_PENSION", None),
        ("LEAVE", Some("PUBLIC_PENSION")),
        ("LEAVE", None),
    ] {
        let last: Option<String> = sqlx::query_scalar(
            "SELECT detail->>'last_reason' FROM payroll_run_exceptions WHERE run_id = $1 AND status = 'OPEN'",
        )
        .bind(run)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(last.as_deref(), offered, "{reason}");
        let asked = open(&desk, run).await;
        let answered = desk.resolve(run, asked["Changed"], "CONFIRM", reason).await;
        assert_eq!(answered, Ok(()));
        run = next_month(&desk, run, &people).await;
    }
}
