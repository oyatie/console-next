// SPDX-License-Identifier: LicenseRef-Proprietary
//! Work on a public holiday at a company that never confirmed an overtime rule. HR's entry alone
//! makes it holiday work: the run asks about it where nobody approved it, and only there.
use super::*;
use console_attendance_application::overtime::{OvertimeAction, OvertimeDecisionInput};

#[path = "unapproved_hours_held.rs"]
mod held;
#[path = "hours_past_forty.rs"]
mod past_forty;

const OPEN_MINUTES: i64 = 180;

/// The first two worked the morning of a holiday the month before last; the second person's day is
/// approved. The third did not work on it.
async fn worked_holiday(pool: PgPool) -> (Shop, Date, Uuid) {
    let shop = shop(pool).await;
    let month = month_from_now(-2);
    let days = shop.work_days(month, last_of(month)).await;
    let holiday = days[days.len() / 2];
    let sql = format!(
        "INSERT INTO attendance_public_holidays (holiday_date, name, kind, basis, edition) \
         VALUES ('{holiday}', 'Holiday', 'NATIONAL', 'test', 'test') ON CONFLICT DO NOTHING;"
    );
    attendance::seed(&shop.pool, sql).await;
    let planned = shop.work_days(month, last_of(month)).await;
    assert!(!planned.contains(&holiday));
    for who in &shop.w.people {
        shop.record(*who, &planned, "9-18").await;
    }
    for who in &shop.w.people[..2] {
        shop.record(*who, &[holiday], "9-12").await;
    }
    attendance::seed(
        &shop.pool,
        format!(
            "UPDATE users SET employee_id = '{}' WHERE id = '{}'",
            shop.w.people[2], shop.w.admin
        ),
    )
    .await;
    approve(&shop, shop.w.people[1], holiday).await;
    shop.close_month(month).await;
    let run = shop.run(month, last_of(month)).await;
    shop.calculate(run, 0).await;
    (shop, holiday, run)
}

async fn approve(shop: &Shop, who: Uuid, day: Date) {
    let decision = OvertimeDecisionInput {
        work_date: day,
        from_minutes: 540,
        to_minutes: 720,
        action: OvertimeAction::PostApproved,
        reason: "Worked as asked".into(),
        non_work: None,
        cancels_id: None,
    };
    let (store, hr, key) = (&shop.w.store, shop.w.hr(), attendance::key());
    let decided = store.decide_overtime(&hr, who, &key, decision, |_| {
        Box::pin(async {
            Ok(Box::new(|_| Ok(true)) as console_attendance_adapter_postgres::BoardReadAccess)
        })
    });
    decided.await.unwrap();
}

impl Shop {
    /// The questions about unapproved hours: whose they are, their status and minutes.
    async fn unapproved(&self, run: Uuid) -> Vec<(Uuid, String, i64)> {
        let asked = self.asked(run).await.into_iter();
        let minutes = |detail: &Value| detail["overtime_open_minutes"].as_i64();
        asked
            .filter_map(|(_, who, status, detail)| Some((who, status, minutes(&detail)?)))
            .collect()
    }

    /// One press for every open question of the run.
    pub(super) async fn confirm_all(&self, run: Uuid) {
        let open = self.asked(run).await.into_iter().filter(|q| q.2 == "OPEN");
        let ids: Vec<String> = open.map(|q| q.0).collect();
        let yes = json!({"action": "CONFIRM", "exception_ids": ids, "expected_version": self.version(run).await});
        self.done(run, "exceptions/resolve", Some(yes)).await;
    }

    pub(super) async fn decide(&self, run: Uuid, decision: &str) -> (StatusCode, Value) {
        let body = json!({"decision": decision, "reason": "Hours to check", "expected_version": self.version(run).await});
        self.call(&self.decider, "POST", run, "decision", Some(body))
            .await
    }

    async fn approve_run(&self, run: Uuid) {
        let (status, read) = self.decide(run, "APPROVE").await;
        assert_eq!(status, StatusCode::OK, "{read}");
    }

    /// The run of the month after the holiday's, worked as planned.
    async fn next_run(&self) -> Uuid {
        // Nobody enters a row of their own.
        let nobody = "UPDATE users SET employee_id = NULL";
        attendance::seed(&self.pool, nobody.into()).await;
        let next = month_from_now(-1);
        let worked = self.work_days(next, last_of(next)).await;
        for who in &self.w.people {
            self.record(*who, &worked, "9-18").await;
        }
        self.close_month(next).await;
        let run = self.run(next, last_of(next)).await;
        self.calculate(run, 0).await;
        run
    }

    /// Leaves the run's questions as the release before had them: it knew of no unapproved time.
    async fn asked_by_the_release_before(&self) {
        attendance::seed(
            &self.pool,
            "DELETE FROM payroll_run_exceptions WHERE detail ? 'overtime_open_minutes'".into(),
        )
        .await;
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn holiday_hours_nobody_approved_are_asked_about_before_they_are_paid(pool: PgPool) {
    let (shop, holiday, run) = worked_holiday(pool).await;
    let who = shop.w.people[0];
    assert_eq!(
        shop.unapproved(run).await,
        [(who, "OPEN".to_owned(), OPEN_MINUTES)]
    );
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["error"]["code"], "exceptions_open", "{refused}");

    // Approved in the reopened month instead: the question is gone, with nothing left to answer.
    let month = holiday.replace_day(1).unwrap();
    shop.reopened(month, approve(&shop, who, holiday)).await;
    // However often it is calculated again, with a new wage file or without.
    shop.calculate(run, 1).await;
    assert_eq!(shop.unapproved(run).await, []);
    shop.done(run, "calculate", None).await;
    shop.calculate(run, 2).await;
    assert_eq!(shop.unapproved(run).await, []);
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;
}

/// Hours put off to the next run and approved before the run is paid: the next one does not ask
/// about nothing, which would keep that person's pay out of its bank file.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_put_off_and_approved_since_do_not_come_to_the_next_run(pool: PgPool) {
    let (shop, holiday, run) = worked_holiday(pool).await;
    let question = shop.asked(run).await.remove(0).0;
    let later = json!({"action": "HOLD", "reason": "Ask the leader", "expected_version": shop.version(run).await});
    shop.done(run, &format!("exceptions/{question}/resolve"), Some(later))
        .await;
    let month = holiday.replace_day(1).unwrap();
    shop.reopened(month, approve(&shop, shop.w.people[0], holiday))
        .await;
    shop.calculate(run, 1).await;
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;

    let second = shop.next_run().await;
    // Read from the table: a question about nothing is not listed, and still counted for the bank file.
    let carried = "SELECT count(*) FROM payroll_run_exceptions WHERE run_id = $1";
    let carried: i64 = sqlx::query_scalar(carried)
        .bind(second)
        .fetch_one(&shop.pool)
        .await
        .unwrap();
    assert_eq!(carried, 0);
}

/// As many hours on another day are another question. Work on a rest day and on a holiday is no
/// overtime, so nothing but the day tells them apart.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn as_many_hours_on_another_day_are_asked_about_again(pool: PgPool) {
    let (shop, holiday, run) = worked_holiday(pool).await;
    let who = shop.w.people[0];
    shop.confirm_all(run).await;
    let month = holiday.replace_day(1).unwrap();
    let sunday =
        month + Duration::days(i64::from(7 - month.weekday().number_days_from_sunday()) % 7);
    shop.reopened(month, async {
        shop.void(who, holiday).await;
        shop.record(who, &[sunday], "9-12").await;
    })
    .await;
    shop.calculate(run, 1).await;
    let (_, _, status, detail) = shop.asked(run).await.remove(0);
    let asked = json!({sunday.to_string(): OPEN_MINUTES});
    assert_eq!(
        (status.as_str(), &detail["overtime_open_days"]),
        ("OPEN", &asked)
    );
}

/// The release arrives between the calculation and the submission: the run says to calculate it
/// again, asks once, and goes on.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_calculated_before_the_question_existed_asks_it_before_it_is_submitted(pool: PgPool) {
    let (shop, _, run) = worked_holiday(pool).await;
    shop.asked_by_the_release_before().await;
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["error"]["code"], "open_time_not_asked", "{refused}");
    shop.done(run, "calculate", None).await;
    assert_eq!(shop.unapproved(run).await.len(), 1);
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;
}

/// A run submitted before the question existed is not approved with hours nobody was asked about: it
/// goes back, asks and comes again. Whoever submitted it can also take it back.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_submitted_before_the_question_existed_goes_back_to_ask_it(pool: PgPool) {
    let (shop, _, run) = worked_holiday(pool).await;
    for sent_back in [true, false] {
        shop.confirm_all(run).await;
        shop.done(run, "submit", None).await;
        shop.asked_by_the_release_before().await;
        let (status, refused) = shop.decide(run, "APPROVE").await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(refused["error"]["code"], "open_time_not_asked", "{refused}");
        if sent_back {
            let (status, read) = shop.decide(run, "REJECT").await;
            assert_eq!(status, StatusCode::OK, "{read}");
        }
        shop.done(run, "withdraw", None).await;
        shop.done(run, "calculate", None).await;
        assert_eq!(shop.unapproved(run).await.len(), 1);
    }
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;
}

/// A run approved before the question existed is paid as it is.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_approved_before_the_question_existed_is_not_asked_again(pool: PgPool) {
    let (shop, _, run) = worked_holiday(pool).await;
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;
    shop.asked_by_the_release_before().await;
    let when = (OffsetDateTime::now_utc() + Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let pay = json!({"scheduled_at": when});
    let (status, read) = shop
        .call(&shop.token, "POST", run, "schedule-disbursement", Some(pay))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{read}");
}
