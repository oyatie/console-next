// SPDX-License-Identifier: LicenseRef-Proprietary
//! Attendance corrected after the pay was entered: entered pay stays, so the run asks about whoever's time is another
//! one than their pay was entered for, and about nobody else.
use super::*;
use console_platform_test_support::bank_account::seed_bank_account;

const PAY: i64 = 2_000_000;

/// The run of last month, which everybody worked as planned, calculated on their pay.
async fn paid_month(pool: PgPool) -> (Shop, Date, Vec<Date>, Uuid) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let days = shop.work_days(month, last_of(month)).await;
    for who in shop.w.people {
        shop.record(who, &days, "9-18").await;
    }
    shop.close_month(month).await;
    let run = shop.run(month, last_of(month)).await;
    shop.calculate(run, 0).await;
    (shop, month, days, run)
}

/// An open question about `changed` time beside `won`.
fn kept(who: Uuid, status: &str, won: i64, changed: &[(&str, i64, i64)]) -> runs::Question {
    let changed = changed
        .iter()
        .map(|(of, from, to)| json!({"of": of, "from": from, "to": to}));
    let changed: Vec<Value> = changed.collect();
    let detail = json!({"hours_changed": changed, "entered_won": won});
    (who, status.into(), detail)
}

impl Shop {
    /// Records `value` for `day` in place of what is recorded.
    pub(super) async fn correct(&self, who: Uuid, day: Date, value: &str) {
        let (store, hr) = (&self.w.store, self.w.hr());
        let read = store.person_month(&hr, who, day.to_string()[..7].into());
        let days = read.await.unwrap().days.into_iter();
        let entry = days.filter(|d| d.date == day).find_map(|d| d.entry);
        self.record_over(entry.map(|entry| entry.id), who, &[day], value)
            .await;
    }

    /// Approved annual leave takes the place of the record of `day`.
    async fn on_leave(&self, who: Uuid, day: Date) {
        self.void(who, day).await;
        attendance::seed(&self.pool, format!(
            "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
             VALUES ('{}','{}',gen_random_uuid(),'{who}','annual',1,'{day}','{day}','approved','{}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],1)",
            self.w.org, self.w.branches[1], self.w.admin
        )).await;
    }

    /// Enters `won` as the pay of `who`, over `revision`.
    pub(super) async fn enter(&self, run: Uuid, who: Uuid, revision: i64, won: i64) {
        let row = json!({"employee_id": who, "source_ref": format!("PAY {revision}"), "expected_revision": revision,
            "payroll": {"monthly_gross_pay_won": won, "base_pay_won": won, "overtime_pay_won": 0,
                "nts_tax_row": {"table_version": "verified", "monthly_income_tax_won": 19_520, "local_income_tax_won": 1_950}},
            "reconciliation": {"imported_gross_won": won, "items": []}});
        self.done(run, "wage-sources", Some(json!({"wage_sources": [row]})))
            .await;
    }

    async fn submit_refused(&self, run: Uuid) {
        let (status, refused) = self.call(&self.token, "POST", run, "submit", None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        assert_eq!(refused["error"]["code"], "exceptions_open", "{refused}");
    }
}

/// Shorter days of two people: the one paid by the hour is asked about, the one paid by the month is not, nor for a day of
/// annual leave. An answer holds for as long as the hours stay.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn fewer_hours_beside_the_same_pay_wait_for_an_answer(pool: PgPool) {
    let (shop, month, days, run) = paid_month(pool).await;
    let [hourly, monthly, _] = shop.w.people;
    let whole = i64::try_from(days.len()).unwrap() * 480;
    shop.asks(run, vec![]).await;
    shop.reopened(month, async {}).await;
    shop.done(run, "calculate", None).await;
    shop.asks(run, vec![]).await;

    shop.reopened(month, async {
        shop.correct(hourly, days[0], "9-12").await;
        shop.correct(monthly, days[0], "9-12").await;
        shop.on_leave(monthly, days[1]).await;
    })
    .await;
    shop.done(run, "calculate", None).await;
    let fewer = |status: &str| {
        let changed = [("REGULAR", whole, whole - 300)];
        kept(hourly, status, PAY, &changed)
    };
    let first = shop.asks(run, vec![fewer("OPEN")]).await;
    shop.submit_refused(run).await;
    // The question is none about a bank account: everybody has one, and the run says so.
    for who in shop.w.people {
        seed_bank_account(&shop.pool, shop.w.org, who, shop.w.admin, true).await;
    }
    let read = |only: &str| {
        let path = format!("/api/v1/payroll/runs/{run}{only}");
        let shop = &shop;
        async move {
            send(&shop.rt, &shop.keys, "GET", &path, &shop.token, None)
                .await
                .1
        }
    };
    let (all, without) = (read("").await, read("?missing_bank_only=true").await);
    assert_eq!(all["exceptions_open"], 1, "{all}");
    assert_eq!(all["missing_bank_account_count"], 0, "{all}");
    assert_eq!(without["lines_total"], 0, "{without}");
    shop.done(run, "calculate", None).await;
    assert_eq!(shop.asks(run, vec![fewer("OPEN")]).await, first);

    shop.confirm_all(run).await;
    for _ in 0..2 {
        shop.done(run, "calculate", None).await;
        shop.asks(run, vec![fewer("CONFIRMED")]).await;
    }
    // The same hours of another close need no second answer, other hours do.
    shop.reopened(month, async {}).await;
    shop.done(run, "calculate", None).await;
    shop.asks(run, vec![fewer("CONFIRMED")]).await;
    shop.reopened(month, shop.correct(hourly, days[1], "9-12"))
        .await;
    shop.done(run, "calculate", None).await;
    let changed = [("REGULAR", whole, whole - 600)];
    let more = kept(hourly, "OPEN", PAY, &changed);
    assert_eq!(shop.asks(run, vec![more]).await, first);
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
}

/// The month is corrected while the run waits for approval: one person worked a day more, another one a day less.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_changed_under_a_submitted_run_are_asked_about_once_it_is_taken_back(pool: PgPool) {
    let (shop, month, days, run) = paid_month(pool).await;
    let [hourly, monthly, unsaid] = shop.w.people;
    let worked = i64::try_from(days.len()).unwrap();
    shop.done(run, "submit", None).await;
    let sunday =
        month + Duration::days(i64::from(7 - month.weekday().number_days_from_sunday()) % 7);
    shop.reopened(month, async {
        shop.record(hourly, &[sunday], "9-12").await;
        shop.correct(monthly, days[0], &absent()).await;
        shop.void(unsaid, days[0]).await;
    })
    .await;
    let (status, refused) = shop.decide(run, "APPROVE").await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    shop.done(run, "withdraw", None).await;
    shop.done(run, "calculate", None).await;
    let less = [
        ("DAYS", worked, worked - 1),
        ("REGULAR", worked * 480, (worked - 1) * 480),
    ];
    let more = [("DAYS", worked, worked + 1), ("HOLIDAY", 0, 180)];
    let asked = shop.asked(run).await.into_iter();
    let asked = asked.filter(|q| q.3.get("hours_changed").is_some());
    let mut asked: Vec<runs::Question> = asked.map(|q| (q.1, q.2, q.3)).collect();
    let mut expected = vec![
        kept(hourly, "OPEN", PAY, &more),
        kept(monthly, "OPEN", PAY, &less[..1]),
        kept(unsaid, "OPEN", PAY, &less),
    ];
    for questions in [&mut asked, &mut expected] {
        questions.sort_by_key(|q| q.0);
    }
    assert_eq!(asked, expected);
    shop.submit_refused(run).await;
}

/// Another pay is an answer by itself, a file that states the same one is not, and hours that change later are compared
/// with those the pay was last entered for.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn pay_entered_for_the_changed_hours_answers_by_itself(pool: PgPool) {
    let (shop, month, days, run) = paid_month(pool).await;
    let who = shop.w.people[0];
    let whole = i64::try_from(days.len()).unwrap() * 480;
    shop.reopened(month, shop.correct(who, days[0], "9-12"))
        .await;
    // The next file has the same pay for them, and the run is calculated with it.
    shop.enter(run, who, 1, PAY).await;
    let changed = [("REGULAR", whole, whole - 300)];
    shop.asks(run, vec![kept(who, "OPEN", PAY, &changed)]).await;
    shop.enter(run, who, 2, PAY - 60_000).await;
    shop.asks(run, vec![]).await;

    shop.reopened(month, shop.correct(who, days[1], "9-12"))
        .await;
    shop.done(run, "calculate", None).await;
    let changed = [("REGULAR", whole - 300, whole - 600)];
    let again = kept(who, "OPEN", PAY - 60_000, &changed);
    shop.asks(run, vec![again]).await;
    // Back to the hours the pay was entered for.
    shop.reopened(month, shop.correct(who, days[1], "9-18"))
        .await;
    shop.done(run, "calculate", None).await;
    shop.asks(run, vec![]).await;

    // The hours and their pay change before the run is calculated again.
    shop.reopened(month, shop.correct(who, days[2], "9-12"))
        .await;
    shop.enter(run, who, 3, PAY - 120_000).await;
    shop.asks(run, vec![]).await;
    shop.done(run, "submit", None).await;
}
