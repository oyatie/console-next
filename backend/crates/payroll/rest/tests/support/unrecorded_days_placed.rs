// SPDX-License-Identifier: LicenseRef-Proprietary
//! A company that entered its workplace late: people hired earlier are placed only from a day within the month, and
//! attendance holds nothing of them before it.
use super::*;

impl Shop {
    async fn placed_from(&self, from: Date) {
        let moved = format!(
            "SET session_replication_role = replica; \
             UPDATE employment_assignments SET valid_from = '{from}' WHERE org_id = '{}'; \
             RESET session_replication_role",
            self.w.org
        );
        attendance::seed(&self.pool, moved).await;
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
