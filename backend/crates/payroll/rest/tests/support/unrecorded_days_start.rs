// SPDX-License-Identifier: LicenseRef-Proprietary
//! A company that began within a month closes it without a word on the days before: nobody has said whether its people
//! worked then, on paper or elsewhere.
use super::*;
use console_attendance_application::CloseMonth;

impl Shop {
    /// The company's first schedule applies from `planned` and it operates from `start`.
    async fn began(&self, planned: Date, start: Date) {
        let (org, admin) = (self.w.org, self.w.admin);
        let began = format!(
            "SET session_replication_role = replica; \
             UPDATE attendance_schedule_layers SET effective_from = '{planned}' WHERE effective_from < '{planned}'; \
             UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = '{start} 00:00+09', go_live_by = '{admin}', \
               go_live_preview_digest = repeat('a', 64) WHERE org_id = '{org}'; \
             RESET session_replication_role"
        );
        attendance::seed(&self.pool, began).await;
    }

    /// Submitting waits for the answer, and one answer for all of `ids` is enough.
    async fn nobody_worked(&self, run: Uuid, ids: Vec<String>) {
        let (status, refused) = self.call(&self.token, "POST", run, "submit", None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        let version = self.version(run).await;
        let answer = json!({"action": "CONFIRM", "reason": "Nobody worked", "exception_ids": ids, "expected_version": version});
        self.done(run, "exceptions/resolve", Some(answer)).await;
        self.done(run, "submit", None).await;
    }
}

/// The schedule began on the 8th and the company on the 14th: the days before are one question, which keeps the hours
/// planned from the 8th on. Only pay by the hour or day depends on it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_the_days_before_the_company_began(pool: PgPool) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let [planned, start] = [8, 14].map(|day| month.replace_day(day).unwrap());
    shop.began(planned, start).await;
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
    shop.nobody_worked(run, ids).await;
}

/// The first pay run of a new customer: it is paid within the month the company went live in, with the hours of the
/// month before. That month closes though nothing is recorded in it, says of whom, and the run asks whoever is paid by
/// the hour.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_first_run_after_going_live_is_paid_with_the_month_before(pool: PgPool) {
    let shop = shop(pool).await;
    attendance::name_everybody(&shop.pool).await;
    let (before, month) = (month_from_now(-1), month_from_now(0));
    let start = (OffsetDateTime::now_utc() + Duration::hours(9)).date();
    shop.began(start, start).await;

    let input = CloseMonth {
        month: before.to_string()[..7].into(),
        branch_scope: None,
        attest: true,
    };
    let read = shop.w.store.close_checks(&shop.w.hr(), &input).await;
    let read = read.unwrap();
    // The screen offers it, with everybody's name and all of its days.
    assert!(read.can_close && !read.nothing_recorded);
    let [line] = &read.before_start[..] else {
        panic!("{:?}", read.before_start);
    };
    assert_eq!(
        (line.from, line.to, line.people),
        (before, last_of(before), 3)
    );
    assert!(line.named.len() == 3 && line.named.iter().all(|n| !n.name.is_empty()));
    let paid = month.replace_day(25).unwrap();
    let hours = (before, last_of(before));
    let run = shop.run_over((month, last_of(month)), paid, hours).await;
    let attest = || Some(json!({"attest": true}));
    let early = shop.call(&shop.token, "POST", run, "close-attendance", attest());
    let (status, refused) = early.await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    shop.close_month(before).await;
    shop.calculate(run, 0).await;

    let days: Vec<Date> = (1..=last_of(before).day())
        .map(|day| before.replace_day(day).unwrap())
        .collect();
    let (who, status, mut detail) = shop.about(0, "OPEN", &[(None, &days)]);
    detail["uncounted_days"][0]["scheduled_minutes"] = json!(0);
    let ids = shop.asks(run, vec![(who, status, detail)]).await;
    shop.nobody_worked(run, ids).await;
}
