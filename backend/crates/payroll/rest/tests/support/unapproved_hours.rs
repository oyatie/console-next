// SPDX-License-Identifier: LicenseRef-Proprietary
//! Work on a public holiday at a company that never confirmed an overtime rule. HR's entry alone
//! makes it holiday work: the run asks about it where nobody approved it, and only there.
use super::*;
use console_attendance_application::overtime::{OvertimeAction, OvertimeDecisionInput};

const OPEN_MINUTES: i64 = 180;

/// The first two worked the morning of last month's holiday; the second person's day is approved. The
/// third did not work on it.
async fn worked_holiday(pool: PgPool) -> (Shop, Date, Uuid) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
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
    async fn confirm_all(&self, run: Uuid) {
        let open = self.asked(run).await.into_iter().filter(|q| q.2 == "OPEN");
        let ids: Vec<String> = open.map(|q| q.0).collect();
        let yes = json!({"action": "CONFIRM", "exception_ids": ids, "expected_version": self.version(run).await});
        self.done(run, "exceptions/resolve", Some(yes)).await;
    }

    async fn approve_run(&self, run: Uuid) -> StatusCode {
        let yes = json!({"decision": "APPROVE", "expected_version": self.version(run).await});
        let (status, read) = self
            .call(&self.decider, "POST", run, "decision", Some(yes))
            .await;
        assert_eq!(status, StatusCode::OK, "{read}");
        status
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
    shop.calculate(run, 1).await;
    assert_eq!(shop.unapproved(run).await, []);
    shop.done(run, "submit", None).await;
    shop.approve_run(run).await;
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

/// A run already submitted is decided as it is, and one already approved is not asked again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_submitted_before_the_question_existed_is_decided_without_it(pool: PgPool) {
    let (shop, _, run) = worked_holiday(pool).await;
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
    shop.asked_by_the_release_before().await;
    shop.approve_run(run).await;
    assert_eq!(shop.unapproved(run).await, []);
    let when = (OffsetDateTime::now_utc() + Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let pay = json!({"scheduled_at": when});
    let (status, read) = shop
        .call(&shop.token, "POST", run, "schedule-disbursement", Some(pay))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{read}");
}
