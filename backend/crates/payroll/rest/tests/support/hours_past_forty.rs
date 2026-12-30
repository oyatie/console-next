// SPDX-License-Identifier: LicenseRef-Proprietary
//! The month before the one in which a company was upgraded, once work past 40 hours a week counts from that month on:
//! still open, its sixth day is overtime and the run asks about it; closed by the previous release, the run, its wage
//! ledger and its questions show what they would without the rule, also after the month was opened and closed again.
use super::*;
use console_payroll_adapter_postgres::exports::load_wage_ledger_in_tx;

/// The month from which work past 40 hours a week counts.
async fn counts_from(shop: &Shop, month: Date) {
    let sql = format!("UPDATE attendance_recognition_rules SET effective_month = '{month}'");
    attendance::seed(&shop.pool, sql).await;
}

/// Last month, worked as planned, and by the first person on a Saturday morning after five full days too.
async fn sixth_day(pool: PgPool) -> (Shop, Date, Date) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    counts_from(&shop, month_from_now(0)).await;
    let days = shop.work_days(month, last_of(month)).await;
    for who in &shop.w.people {
        shop.record(*who, &days, "9-18").await;
    }
    let full = |day: &Date| (1..=5).all(|back| days.contains(&(*day - Duration::days(back))));
    let mut after = days.iter().map(|day| *day + Duration::days(1));
    let saturday = after.find(full).unwrap();
    shop.record(shop.w.people[0], &[saturday], "9-12").await;
    let link = format!(
        "UPDATE users SET employee_id = '{}' WHERE id = '{}'",
        shop.w.people[2], shop.w.admin
    );
    attendance::seed(&shop.pool, link).await;
    (shop, month, saturday)
}

impl Shop {
    /// Closes `month` as the previous release does: the close and the lock of its period, no snapshot.
    async fn closed_by_the_previous_release(&self, month: Date) {
        attendance::seed(&self.pool, format!(
            "WITH lock AS (INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
               VALUES ('{org}', 'payroll', '{month}', '{last}', 'attendance close', '{admin}') RETURNING id) \
             INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by, period_lock_id) \
             SELECT '{org}', '{month}', NULL, '{{}}'::jsonb, '{admin}', id FROM lock",
            org = self.w.org, last = last_of(month), admin = self.w.admin
        )).await;
    }

    async fn lines(&self, run: Uuid) -> Value {
        let path = format!("/api/v1/payroll/runs/{run}");
        let (status, read) = send(&self.rt, &self.keys, "GET", &path, &self.token, None).await;
        assert_eq!(status, StatusCode::OK, "{read}");
        read["lines"].clone()
    }

    /// An approved run's lines and its wage ledger, which is what its export writes.
    async fn paid(&self, run: Uuid) -> (Value, String) {
        let mut tx = self.org_tx().await;
        let ledger = load_wage_ledger_in_tx(&mut tx, run).await.unwrap();
        (self.lines(run).await, format!("{ledger:?}"))
    }

    /// The first person's hours on the run: regular and overtime minutes.
    async fn first_hours(&self, run: Uuid) -> (Value, Value) {
        let lines = self.lines(run).await;
        let who = json!(self.w.people[0]);
        let mut lines = lines.as_array().unwrap().iter();
        let line = lines.find(|line| line["employee_id"] == who);
        let line = line.unwrap();
        (
            line["regular_minutes"].clone(),
            line["overtime_minutes"].clone(),
        )
    }

    /// What the run asks about the first person: its status, the hours of overtime, and the minutes nobody approved.
    async fn about_overtime(&self, run: Uuid) -> Vec<(String, Value, Value)> {
        let asked = self.asked(run).await.into_iter();
        asked
            .map(|(_, who, status, detail)| {
                assert_eq!(who, self.w.people[0], "{detail}");
                let of = |key: &str| detail[key].clone();
                (status, of("overtime_minutes"), of("overtime_open_minutes"))
            })
            .collect()
    }
}

/// Nobody approved the Saturday: the run asks. Once it is approved, it asks about overtime without an amount.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_month_counts_the_sixth_day_as_overtime_and_the_run_asks_about_it(pool: PgPool) {
    let (shop, month, saturday) = sixth_day(pool).await;
    counts_from(&shop, month).await;
    shop.close_month(month).await;
    let run = shop.run(month, last_of(month)).await;
    shop.calculate(run, 0).await;
    let whole = i64::try_from(shop.work_days(month, last_of(month)).await.len()).unwrap() * 480;
    assert_eq!(
        shop.first_hours(run).await,
        (json!(whole), json!(OPEN_MINUTES))
    );
    let asks = |open: i64| vec![("OPEN".to_owned(), json!(OPEN_MINUTES), json!(open))];
    assert_eq!(shop.about_overtime(run).await, asks(OPEN_MINUTES));

    shop.reopened(month, approve(&shop, shop.w.people[0], saturday))
        .await;
    shop.done(run, "calculate", None).await;
    assert_eq!(shop.about_overtime(run).await, asks(0));
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["error"]["code"], "exceptions_open", "{refused}");
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_closed_by_the_previous_release_pays_and_asks_as_before(pool: PgPool) {
    let (shop, month, saturday) = sixth_day(pool).await;
    shop.closed_by_the_previous_release(month).await;
    let run = shop.run(month, last_of(month)).await;
    counts_from(&shop, month).await;
    shop.calculate(run, 0).await;
    let days = shop.work_days(month, last_of(month)).await.len();
    let whole = i64::try_from(days).unwrap() * 480 + OPEN_MINUTES;
    let first_count = (json!(whole), json!(0));
    assert_eq!(shop.first_hours(run).await, first_count);
    // The question about hours nobody approved is as old as the entry. It names no overtime.
    let asks = |status: &str| vec![(status.to_owned(), json!(0), json!(OPEN_MINUTES))];
    assert_eq!(shop.about_overtime(run).await, asks("OPEN"));
    shop.confirm_all(run).await;

    // Opened and closed again with nothing changed: no figure moves and nothing is asked, about changed hours either.
    shop.reopened(month, async {}).await;
    shop.done(run, "calculate", None).await;
    assert_eq!(shop.first_hours(run).await, first_count);
    assert_eq!(shop.about_overtime(run).await, asks("CONFIRMED"));
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;

    // The approved run and its wage ledger stay, whatever happens to the month.
    let shown = shop.paid(run).await;
    shop.reopened(month, approve(&shop, shop.w.people[0], saturday))
        .await;
    assert_eq!(shop.paid(run).await, shown);
}
