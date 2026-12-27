// SPDX-License-Identifier: LicenseRef-Proprietary
//! A company that began within a month closes it without a word on the days before: nobody has said whether its people
//! worked then, on paper or elsewhere.
use super::*;

/// The schedule began on the 8th and the company on the 14th: the days before are one question, which keeps the hours
/// planned from the 8th on. Only pay by the hour or day depends on it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_the_days_before_the_company_began(pool: PgPool) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let [planned, start] = [8, 14].map(|day| month.replace_day(day).unwrap());
    let (org, admin) = (shop.w.org, shop.w.admin);
    let began = format!(
        "SET session_replication_role = replica; \
         UPDATE attendance_schedule_layers SET effective_from = '{planned}' WHERE effective_from < '{planned}'; \
         UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = '{start} 00:00+09', go_live_by = '{admin}', \
           go_live_preview_digest = repeat('a', 64) WHERE org_id = '{org}'; \
         RESET session_replication_role"
    );
    attendance::seed(&shop.pool, began).await;
    let days = shop.work_days(start, last_of(month)).await;
    for who in shop.w.people {
        shop.record(who, &days, "=").await;
    }
    shop.close_month(month).await;
    let run = shop.run(month, last_of(month)).await;
    shop.calculate(run, 0).await;

    let work = shop.work_days(planned, start - Duration::days(1)).await;
    let unplanned = (1..8).map(|day| month.replace_day(day).unwrap());
    let before: Vec<Date> = unplanned.chain(work.iter().copied()).collect();
    let said = [
        (true, note("days_asked", 1, &before)),
        (false, note("days_in_monthly_pay", 1, &before)),
        (true, note("wage_unit_missing", 1, &before)),
    ];
    assert_eq!(shop.stated(run).await, said);
    let (who, status, mut detail) = shop.about(0, "OPEN", &[(None, &before)]);
    for span in detail["uncounted_days"].as_array_mut().unwrap() {
        let within = |day: &&Date| {
            let day = day.to_string();
            span["from"].as_str().unwrap() <= day.as_str()
                && day.as_str() <= span["to"].as_str().unwrap()
        };
        let minutes = work.iter().filter(within).count() * 480;
        span["scheduled_minutes"] = json!(minutes);
    }
    let ids = shop.asks(run, vec![(who, status, detail)]).await;
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let version = shop.version(run).await;
    let answer = json!({"action": "CONFIRM", "reason": "Nobody worked", "exception_ids": ids, "expected_version": version});
    shop.done(run, "exceptions/resolve", Some(answer)).await;
    shop.done(run, "submit", None).await;
}
