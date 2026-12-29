// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month closed before it ended, or locked again without a record: its planned days are paid at
//! zero minutes, so a run asks about them. Attendance is recorded, closed and reopened by its own
//! store, always in months around today; only the calendar is moved on.
use super::*;
use console_attendance_application::records::VoidInput;
use console_platform_db::period_lock::{UnlockWrite, relock_expired_in_tx, unlock_in_tx};
use time::Date;

#[path = "unrecorded_days_answers.rs"]
mod answers;
#[path = "hours_changed.rs"]
mod hours_changed;
#[path = "left_run_settlement.rs"]
mod left_run;
#[path = "unrecorded_days_placed.rs"]
mod placed;
#[path = "unrecorded_days_reads.rs"]
mod reads;
#[path = "unrecorded_days_runs.rs"]
mod runs;
#[path = "unrecorded_days_shop.rs"]
mod shop;
#[path = "unrecorded_days_start.rs"]
mod start;
#[path = "unapproved_hours.rs"]
mod unapproved;
use shop::{Shop, contract, holiday, hourly_wage, last_of, month_from_now, paper, shop};

/// The last day of a period that is paid on the 25th.
const CUT: u8 = 20;

impl Shop {
    async fn org_tx(&self) -> sqlx::Transaction<'_, sqlx::Postgres> {
        let mut tx = self.pool.begin().await.unwrap();
        let armed = sqlx::query("SELECT set_config('app.current_org', $1, true)")
            .bind(self.w.org.to_string());
        armed.execute(tx.as_mut()).await.unwrap();
        tx
    }

    /// Voids the record of `day`.
    async fn void(&self, who: Uuid, day: Date) {
        let (store, hr) = (&self.w.store, self.w.hr());
        let read = store.person_month(&hr, who, day.to_string()[..7].into());
        let days = read.await.unwrap().days.into_iter();
        let entry = days.filter(|d| d.date == day).find_map(|d| d.entry);
        let void = VoidInput {
            reason: "WRONG_PERSON".into(),
            evidence: paper(),
        };
        let (key, entry) = (attendance::key(), entry.unwrap().id);
        store.void_entry(&hr, &key, entry, void).await.unwrap();
    }

    /// Reopens the closed `month`, lets `change` correct it and locks it again.
    async fn reopened(&self, month: Date, change: impl Future<Output = ()>) {
        let lock: Uuid = sqlx::query_scalar("SELECT id FROM period_locks WHERE period_start = $1 AND pay_group_id IS NULL ORDER BY locked_at DESC LIMIT 1")
            .bind(month)
            .fetch_one(&self.pool)
            .await
            .unwrap();
        let mut tx = self.org_tx().await;
        let unlock = UnlockWrite {
            unlocked_by: self.w.admin,
            approved_by: None,
            step_up_assertion_id: Uuid::new_v4(),
            reason_code: "RETRO_CORRECTION",
            note: Some("correction"),
            relock_at: OffsetDateTime::now_utc() + Duration::days(1),
            review_required: true,
        };
        unlock_in_tx(&mut tx, lock, &unlock).await.unwrap();
        tx.commit().await.unwrap();
        change.await;
        attendance::seed(
            &self.pool,
            format!("UPDATE period_locks SET relock_at = clock_timestamp() WHERE id = '{lock}'"),
        )
        .await;
        let mut tx = self.org_tx().await;
        assert_eq!(relock_expired_in_tx(&mut tx).await.unwrap().len(), 1);
        tx.commit().await.unwrap();
    }
}

/// The word that records an absence.
fn absent() -> String {
    let words = include_str!("../../../../attendance/domain/data/entry-words.json");
    let words: Value = serde_json::from_str(words).unwrap();
    words["words"]["absent"][0].as_str().unwrap().into()
}

/// How the close states `days` of `people`.
fn note(code: &str, people: usize, days: &[Date]) -> String {
    let (from, to) = (days[0], days[days.len() - 1]);
    format!("{code}:{people}:{}:{from}:{to}", days.len())
}

/// Paid from the 21st to the 20th: the days had passed when the run was calculated.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_planned_days_its_early_close_left_without_a_record(pool: PgPool) {
    let shop = shop(pool).await;
    shop.close_early().await;
    let from = month_from_now(1).replace_day(CUT + 1).unwrap();
    let to = month_from_now(2).replace_day(CUT).unwrap();
    let days = shop.work_days(from, to).await;
    assert!(days.contains(&holiday()));
    // The third person was on leave until the month's end.
    let third = shop.work_days(month_from_now(2), to).await;
    shop.on(to + Duration::days(1)).await;
    let run = shop.run(from, to).await;
    let said = [
        (true, note("days_asked", 1, &days)),
        (false, note("days_in_monthly_pay", 1, &days)),
        (true, note("wage_unit_missing", 1, &third)),
    ];
    assert_eq!(shop.stated(run).await, said);
    shop.calculate(run, 0).await;
    let asked = shop.about(0, "OPEN", &[(None, &days)]);
    shop.asks(run, vec![asked]).await;
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // The check works out once when the run was calculated, not for every person and day.
    let mut tx = shop.org_tx().await;
    console_payroll_adapter_postgres::lifecycle::close_preflight_in_tx(&mut tx, run)
        .await
        .unwrap();
    let scans: i64 = sqlx::query_scalar(
        "SELECT COALESCE(seq_scan, 0) + COALESCE(idx_scan, 0) FROM pg_stat_xact_user_tables WHERE relname = 'payroll_line_calculations'",
    )
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert!(scans <= 2, "{scans} scans");
}

/// Once their contract or payroll's wage record says they are paid by the hour, the others are
/// asked about as well, and one reason answers everyone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_reason_answers_the_questions_about_several_people(pool: PgPool) {
    let shop = shop(pool).await;
    shop.close_early().await;
    let (from, to) = (month_from_now(2), last_of(month_from_now(2)));
    let days = shop.work_days(from, to).await;
    let paid = contract(&shop.w, shop.w.people[1], "HOURLY", from)
        + &hourly_wage(&shop.w, shop.w.people[2], from);
    attendance::seed(&shop.pool, paid).await;
    shop.on(to + Duration::days(1)).await;
    let run = shop.run(from, to).await;
    assert_eq!(
        shop.stated(run).await,
        [(true, note("days_asked", 3, &days))]
    );
    shop.calculate(run, 0).await;
    let everyone = |status: &str| {
        [0, 1, 2]
            .map(|who| shop.about(who, status, &[(None, &days)]))
            .to_vec()
    };
    let mut ids = shop.asks(run, everyone("OPEN")).await;

    let old = shop.version(run).await;
    let known = ids.clone();
    let answer_of = |version: &Value, ids: &[String]| {
        Some(
            json!({"action": "CONFIRM", "reason": "Nobody worked", "exception_ids": ids, "expected_version": version}),
        )
    };
    let path = "exceptions/resolve";
    // Somebody calculates the run again: a screen of before, or one that names none, answers nobody.
    shop.calculate(run, 1).await;
    for version in [old, Value::Null] {
        let (status, refused) = shop
            .call(&shop.token, "POST", run, path, answer_of(&version, &known))
            .await;
        assert_eq!(
            (status, &refused["error"]["code"]),
            (StatusCode::CONFLICT, &json!("stale_version"))
        );
        shop.asks(run, everyone("OPEN")).await;
    }
    let version = shop.version(run).await;
    let answer = |ids: &[String]| answer_of(&version, ids);
    // The last question is not the run's: the ones before it are not answered either.
    ids.push(Uuid::max().to_string());
    let (status, refused) = shop
        .call(&shop.token, "POST", run, path, answer(&ids))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    shop.asks(run, everyone("OPEN")).await;
    for bad in [
        answer(&[]),
        Some(json!({"action": "HOLD", "exception_ids": known, "expected_version": version})),
    ] {
        let (status, refused) = shop.call(&shop.token, "POST", run, path, bad).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    }

    let done = shop.done(run, path, answer(&known)).await;
    assert_eq!(done, json!({"resolved": 3}));
    shop.asks(run, everyone("CONFIRMED")).await;
    let answered: i64 = sqlx::query_scalar("SELECT count(*) FROM payroll_run_exceptions x JOIN audit_events a ON a.target_id = x.id::text AND a.action = 'payroll_run.exception_resolve' AND a.after_snap->'detail' = x.detail WHERE x.run_id = $1 AND x.resolved_reason = 'Nobody worked'")
        .bind(run)
        .fetch_one(&shop.pool)
        .await
        .unwrap();
    assert_eq!(answered, 3);
    let (status, refused) = shop
        .call(&shop.token, "POST", run, path, answer(&known))
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    shop.done(run, "submit", None).await;
}

/// Paid for the calendar month on a day within it: the run asks about the days that have passed,
/// states the ones still to come and goes ahead. The next one asks about those, once. An answer
/// stays with its days when the run is calculated again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_next_run_asks_about_days_that_were_still_to_come(pool: PgPool) {
    let shop = shop(pool).await;
    shop.close_early().await;
    let [month, next, after] = [1, 2, 3].map(month_from_now);
    let cut = month.replace_day(CUT).unwrap();
    let tomorrow = cut + Duration::days(1);
    let passed = shop.work_days(month, cut).await;
    let to_come = shop.work_days(tomorrow, last_of(month)).await;
    let confirm = async |run: Uuid, question: &String| {
        let confirm =
            Some(json!({"action": "CONFIRM", "expected_version": shop.version(run).await}));
        shop.done(run, &format!("exceptions/{question}/resolve"), confirm)
            .await;
    };
    shop.on(tomorrow).await;
    let first = shop.run(month, last_of(month)).await;
    let all = shop.work_days(month, last_of(month)).await;
    let said = [
        (true, note("days_asked", 1, &passed)),
        (true, note("days_to_come", 1, &to_come)),
        (false, note("days_in_monthly_pay", 1, &all)),
    ];
    assert_eq!(shop.stated(first).await, said);
    shop.calculate(first, 0).await;
    let open = shop.about(0, "OPEN", &[(None, &passed)]);
    confirm(first, &shop.asks(first, vec![open]).await[0]).await;

    // Four days later: only the days that have passed since are a new question.
    let later = tomorrow + Duration::days(4);
    shop.on(later).await;
    shop.calculate(first, 1).await;
    let since = shop.work_days(tomorrow, later - Duration::days(1)).await;
    let kept = shop.about(0, "CONFIRMED", &[(None, &passed)]);
    let new = shop.about(0, "OPEN", &[(None, &since)]);
    let ids = shop.asks(first, vec![kept.clone(), new]).await;
    confirm(first, &ids[1]).await;
    // An answer keeps the hours it was given for.
    let longer = format!(
        "UPDATE attendance_close_snapshot_days SET planned_minutes = 600 WHERE work_date = '{}'",
        since[0]
    );
    attendance::seed(&shop.pool, longer).await;
    shop.calculate(first, 2).await;
    let answered = shop.about(0, "CONFIRMED", &[(None, &since)]);
    let both = shop.asked(first).await.into_iter().map(|q| (q.1, q.2, q.3));
    let both: Vec<_> = both.collect();
    assert!(both.len() == 2 && both.contains(&kept) && both.contains(&answered));
    shop.done(first, "submit", None).await;

    // Approving it once the days have passed is not refused: it said they were to come.
    shop.on(next).await;
    let approve =
        Some(json!({"decision": "APPROVE", "expected_version": shop.version(first).await}));
    let (status, read) = shop
        .call(&shop.decider, "POST", first, "decision", approve)
        .await;
    assert_eq!(status, StatusCode::OK, "{read}");

    // An older release did not store what a holiday was planned as; the schedule still says it.
    let unsaid = "UPDATE attendance_close_snapshot_days SET planned_minutes = NULL";
    attendance::seed(&shop.pool, unsaid.into()).await;
    shop.on(after).await;
    let second = shop.run(next, last_of(next)).await;
    shop.calculate(second, 0).await;
    let rest = shop.work_days(later, last_of(month)).await;
    assert!(rest.contains(&holiday()));
    let own = shop.work_days(next, last_of(next)).await;
    let open = shop.about(0, "OPEN", &[(Some(month), &rest), (None, &own)]);
    confirm(second, &shop.asks(second, vec![open]).await[0]).await;
    shop.done(second, "submit", None).await;

    let third = shop.run(after, last_of(after)).await;
    shop.calculate(third, 0).await;
    shop.asks(third, vec![]).await;
}

/// The close of a month that has passed refuses a planned day without a record; locking it again
/// after a reopening does not.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_record_voided_while_a_month_was_reopened_is_asked_about(pool: PgPool) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let days = shop.work_days(month, last_of(month)).await;
    for who in shop.w.people {
        shop.record(who, &days[1..], "=").await;
        shop.record(who, &days[..1], &absent()).await;
    }
    shop.close_month(month).await;
    let person = shop.w.people[0];
    shop.reopened(month, shop.void(person, days[4])).await;
    let run = shop.run(month, last_of(month)).await;
    // Until payroll's own close takes its next snapshot, the check only says that it will.
    assert_eq!(shop.stated(run).await, []);
    shop.calculate(run, 0).await;
    let one = &days[4..5];
    assert_eq!(shop.stated(run).await, [(true, note("days_asked", 1, one))]);
    let open = shop.about(0, "OPEN", &[(None, one)]);
    shop.asks(run, vec![open]).await;

    // The way out: reopen the month, enter the day, lock it and calculate again.
    let voided = sqlx::query_scalar("SELECT id FROM attendance_entries WHERE kind = 'VOID'")
        .fetch_one(&shop.pool)
        .await
        .unwrap();
    let entered = shop.record_over(Some(voided), person, &days[4..5], "=");
    shop.reopened(month, entered).await;
    shop.calculate(run, 1).await;
    // Paid the same for a day more: that is asked about in its place.
    let asked = shop.asked(run).await;
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].3.get("hours_changed").is_some(), "{asked:?}");
    shop.confirm_all(run).await;
    shop.done(run, "submit", None).await;
}
