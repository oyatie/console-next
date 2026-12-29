// SPDX-License-Identifier: LicenseRef-Proprietary
//! A company that entered its workplace late: people hired earlier are placed only from a day within the month, and
//! attendance holds nothing of them before it.
use super::*;
use console_attendance_application::CloseMonth;

/// An open question about the days from `from` to `to`, which no run lists.
fn unlisted(who: Uuid, from: Date, to: Date) -> runs::Question {
    let days = json!([{"from": from.to_string(), "to": to.to_string()}]);
    (who, "OPEN".into(), json!({ "unlisted_days": days }))
}

impl Shop {
    /// Where the run has each person's hours from, with their regular and overtime minutes.
    async fn hours(&self, run: Uuid) -> Vec<(String, i64, i64)> {
        sqlx::query_as(
            "SELECT time_source, regular_minutes::bigint, overtime_minutes::bigint FROM payroll_draft_lines \
             WHERE run_id = $1 AND calculation_status <> 'VOID' ORDER BY employee_id",
        )
        .bind(run)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn placed_from(&self, from: Date) {
        let org = self.w.org;
        attendance::seed(
            &self.pool,
            format!(
                "UPDATE employment_assignments SET valid_from = '{from}' WHERE org_id = '{org}'"
            ),
        )
        .await;
    }
}

/// The month is recorded from the placement on and closed for all, so the run can close too. It asks about the days
/// before for whoever is paid by the hour, names the day they were placed, and waits for the answer. Placed earlier
/// after all, their days are on the timesheet and nobody is asked.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_the_days_before_a_first_placement(pool: PgPool) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let placed = month.replace_day(5).unwrap();
    shop.placed_from(placed).await;
    let days = shop.work_days(placed, last_of(month)).await;
    for who in shop.w.people {
        shop.record(who, &days, "=").await;
    }
    shop.close_month(month).await;
    let run = shop.run(month, last_of(month)).await;

    let before: Vec<Date> = (1..5).map(|day| month.replace_day(day).unwrap()).collect();
    let said = [
        (true, note("days_asked", 1, &before)),
        (false, note("days_in_monthly_pay", 1, &before)),
        (true, note("wage_unit_missing", 1, &before)),
    ];
    assert_eq!(shop.stated(run).await, said);
    shop.calculate(run, 0).await;
    let (who, status, mut detail) = shop.about(0, "OPEN", &[(None, &before)]);
    detail["uncounted_days"][0]["scheduled_minutes"] = json!(0);
    detail["uncounted_days"][0]["placed_from"] = json!(placed.to_string());
    shop.asks(run, vec![(who, status, detail)]).await;
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    let earlier = async {
        shop.placed_from(month).await;
        let missed = shop.work_days(month, before[3]).await;
        for who in shop.w.people {
            shop.record(who, &missed, "=").await;
        }
    };
    shop.reopened(month, earlier).await;
    shop.calculate(run, 1).await;
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_run_exceptions WHERE run_id = $1 AND status = 'OPEN' \
         AND detail->'uncounted_days' <> '[]'",
    )
    .bind(run)
    .fetch_one(&shop.pool)
    .await
    .unwrap();
    assert_eq!(open, 0);
    // Their pay is the same for more days, which is another question.
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
}

/// Paid this month with the hours of the month before, in which nobody was placed yet: that month closes with nobody in
/// it, so the run waits for no day and asks about all of them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_a_whole_month_before_the_first_placements(pool: PgPool) {
    let shop = shop(pool).await;
    let (before, month) = (month_from_now(-1), month_from_now(0));
    shop.placed_from(month).await;
    let hours = (before, last_of(before));
    let paid = month.replace_day(25).unwrap();
    let run = shop.run_over((month, last_of(month)), paid, hours).await;
    shop.close_month(before).await;
    shop.calculate(run, 0).await;

    let days: Vec<Date> = (1..=last_of(before).day())
        .map(|day| before.replace_day(day).unwrap())
        .collect();
    let (who, status, mut detail) = shop.about(0, "OPEN", &[(None, &days)]);
    detail["uncounted_days"][0]["scheduled_minutes"] = json!(0);
    detail["uncounted_days"][0]["placed_from"] = json!(month.to_string());
    shop.asks(run, vec![(who, status, detail)]).await;
}

/// Imported hours cover the whole month: a timesheet that starts at the placement does not take their place.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn imported_hours_from_before_a_first_placement_stay(pool: PgPool) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let placed = month.replace_day(5).unwrap();
    shop.placed_from(placed).await;
    let (org, import) = (shop.w.org, Uuid::new_v4());
    let mut sql = format!(
        "INSERT INTO data_import_runs (id, org_id, entity_type, status, source_filename, source_format, source_sha256, \
           pay_period_start, pay_period_end, mapping_profile) \
         VALUES ('{import}', '{org}', 'employee_hr', 'APPLIED', 'a.xlsx', 'xlsx', repeat('a', 64), '{month}', '{}', \
           '{{\"target_allowlist\": [\"work_days\"]}}')",
        last_of(month)
    );
    // The column "working hours", by its Korean name, is what makes a row imported attendance.
    for (n, who) in shop.w.people.iter().enumerate() {
        sql.push_str(&format!(
            "; INSERT INTO data_import_rows (org_id, run_id, source_sheet, source_row, source_key, row_status, raw_row, canonical_row) \
             VALUES ('{org}', '{import}', 's', {n} + 1, 'row-{n}', 'CANDIDATE', '{{\"근무시간\": \"168\"}}', jsonb_build_object('source_key', '{who}', \
               'canonical', '{{\"work_days\": \"21\", \"regular_hours\": \"168\", \"overtime_hours\": \"12\"}}'::jsonb))"
        ));
    }
    attendance::seed(&shop.pool, sql).await;
    let run = shop.run(month, last_of(month)).await;
    let imported = vec![("IMPORT".to_owned(), 168 * 60, 12 * 60); 3];
    assert_eq!(shop.hours(run).await, imported);

    let days = shop.work_days(placed, last_of(month)).await;
    for who in shop.w.people {
        shop.record(who, &days, "=").await;
    }
    shop.close_month(month).await;
    assert_eq!(shop.stated(run).await, []);
    shop.calculate(run, 0).await;
    assert_eq!(shop.hours(run).await, imported);
    let asked = shop.asked(run).await;
    assert!(
        asked
            .iter()
            .all(|q| q.3.get("uncounted_days").is_none() && q.3.get("overtime_hours").is_some()),
        "{asked:?}"
    );
    assert_eq!(asked.len(), 3);
}

/// Closed for their workplaces while everybody was placed from the 1st, then placed from the 5th instead: the
/// closes still hold and pay the days before, so nobody is asked about them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_a_close_holds_are_not_asked_about_after_a_later_placement(pool: PgPool) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let days = shop.work_days(month, last_of(month)).await;
    for who in shop.w.people {
        shop.record(who, &days, "=").await;
    }
    for branch in shop.w.branches {
        let month = month.to_string()[..7].into();
        let close = CloseMonth {
            month,
            branch_scope: Some(branch),
            attest: true,
        };
        let closed = shop.w.store.close_month(&shop.w.hr(), close).await;
        closed.unwrap();
    }
    shop.placed_from(month.replace_day(5).unwrap()).await;
    let run = shop.run(month, last_of(month)).await;
    assert_eq!(shop.stated(run).await, []);
    shop.calculate(run, 0).await;
    let whole = i64::try_from(days.len()).unwrap() * 480;
    let hours = vec![("CLOSED_ATTENDANCE".to_owned(), whole, 0); 3];
    assert_eq!(shop.hours(run).await, hours);
    shop.asks(run, vec![]).await;
}

/// Two people hired in a month whose payroll is approved without them are placed from the next month on. That run
/// asks about their first month, whatever they are paid by, as no run lists it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_an_approved_month_before_a_first_placement(pool: PgPool) {
    let shop = shop(pool).await;
    let (first, second) = (month_from_now(-2), month_from_now(-1));
    let hired = first.replace_day(5).unwrap();
    let [hourly, monthly, third] = shop.w.people;
    let late = format!("employee_id IN ('{hourly}', '{monthly}')");
    let days = shop.work_days(first, last_of(first)).await;
    // Hired, and not placed anywhere yet.
    attendance::seed(&shop.pool, format!(
        "UPDATE employment_assignments SET valid_from = '{second}', superseded_at = now() WHERE {late}; \
         UPDATE employees SET hire_on = '{hired}', hire_date = '{hired}' WHERE id IN ('{hourly}', '{monthly}')"
    ))
    .await;
    shop.record(third, &days, "=").await;
    shop.close_month(first).await;
    let run = shop.run(first, last_of(first)).await;
    shop.done(run, "close-attendance", Some(json!({"attest": true})))
        .await;
    shop.pay(run, 0, &[third]).await;
    shop.asks(run, vec![]).await;
    shop.done(run, "submit", None).await;
    let approve = json!({"decision": "APPROVE", "expected_version": shop.version(run).await});
    let (status, read) = shop
        .call(&shop.decider, "POST", run, "decision", Some(approve))
        .await;
    assert_eq!(status, StatusCode::OK, "{read}");

    attendance::seed(
        &shop.pool,
        format!("UPDATE employment_assignments SET superseded_at = NULL WHERE {late}"),
    )
    .await;
    let days = shop.work_days(second, last_of(second)).await;
    for who in shop.w.people {
        shop.record(who, &days, "=").await;
    }
    shop.close_month(second).await;
    let run = shop.run(second, last_of(second)).await;
    shop.calculate(run, 0).await;
    let asked = [hourly, monthly].map(|who| unlisted(who, hired, last_of(first)));
    shop.asks(run, asked.to_vec()).await;

    // The answer stands beside a question about corrected hours, which another pay has ended.
    shop.confirm_all(run).await;
    shop.reopened(second, shop.correct(hourly, days[0], "9-12"))
        .await;
    shop.done(run, "calculate", None).await;
    assert_eq!(shop.asked(run).await.len(), 3);
    shop.enter(run, hourly, 1, 1_900_000).await;
    let answered = asked.map(|(who, _, detail)| (who, "CONFIRMED".into(), detail));
    shop.asks(run, answered.to_vec()).await;
    shop.done(run, "submit", None).await;
}
