// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month closed before it ended, or locked again without a record: its planned days are paid at
//! zero minutes, so a run asks about them. Attendance is recorded, closed and reopened by its own
//! store, always in months around today; only the calendar is moved on.
use super::*;
use console_attendance_application::records::VoidInput;
use console_platform_db::period_lock::{UnlockWrite, relock_expired_in_tx, unlock_in_tx};
use time::Date;

#[path = "unrecorded_days_shop.rs"]
mod shop;
use shop::{Shop, last_of, month_from_now, paper, shop};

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

/// Paid from the 21st to the 20th: the days had passed when the run was calculated.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_asks_about_planned_days_its_early_close_left_without_a_record(pool: PgPool) {
    let shop = shop(pool).await;
    shop.close_early().await;
    let from = month_from_now(1).replace_day(CUT + 1).unwrap();
    let to = month_from_now(2).replace_day(CUT).unwrap();
    let days = shop.work_days(from, to).await;
    shop.on(to + Duration::days(1)).await;
    let run = shop.run(from, to).await;
    let notes = |code: &str| format!("{code}:1:{}", days.len());
    let said = [
        (true, notes("days_asked")),
        (false, notes("days_in_monthly_pay")),
    ];
    assert_eq!(shop.stated(run).await, said);
    shop.calculate(run, 0).await;
    shop.asks(run, "OPEN", &days).await;
    let (status, refused) = shop.call(&shop.token, "POST", run, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
}

/// Paid for the calendar month on a day within it: the run asks about the days that have passed,
/// states the ones still to come and goes ahead. The next one asks about those, once.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_next_run_asks_about_days_that_were_still_to_come(pool: PgPool) {
    let shop = shop(pool).await;
    shop.close_early().await;
    let [month, next, after] = [1, 2, 3].map(month_from_now);
    let cut = month.replace_day(CUT).unwrap();
    let tomorrow = cut + Duration::days(1);
    let passed = shop.work_days(month, cut).await;
    let to_come = shop.work_days(tomorrow, last_of(month)).await;
    let confirm = async |run: Uuid, days: &[Date]| {
        let question = shop.asks(run, "OPEN", days).await;
        let confirm = Some(json!({"action": "CONFIRM"}));
        shop.done(run, &format!("exceptions/{question}/resolve"), confirm)
            .await;
        shop.done(run, "submit", None).await;
    };
    shop.on(tomorrow).await;
    let first = shop.run(month, last_of(month)).await;
    let said = [
        (true, format!("days_asked:1:{}", passed.len())),
        (true, format!("days_to_come:1:{}", to_come.len())),
        (
            false,
            format!("days_in_monthly_pay:1:{}", passed.len() + to_come.len()),
        ),
    ];
    assert_eq!(shop.stated(first).await, said);
    shop.calculate(first, 0).await;
    confirm(first, &passed).await;

    // Approving it once the days have passed is not refused: it said they were to come.
    shop.on(next).await;
    let approve = Some(json!({"decision": "APPROVE"}));
    let (status, read) = shop
        .call(&shop.decider, "POST", first, "decision", approve)
        .await;
    assert_eq!(status, StatusCode::OK, "{read}");

    shop.on(after).await;
    let second = shop.run(next, last_of(next)).await;
    shop.calculate(second, 0).await;
    let days = shop.work_days(tomorrow, last_of(next)).await;
    confirm(second, &days).await;

    let third = shop.run(after, last_of(after)).await;
    shop.calculate(third, 0).await;
    assert_eq!(shop.asked(third).await, []);
}

/// The close of a month that has passed refuses a planned day without a record; locking it again
/// after a reopening does not.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_record_voided_while_a_month_was_reopened_is_asked_about(pool: PgPool) {
    let shop = shop(pool).await;
    let month = month_from_now(-1);
    let days = shop.work_days(month, last_of(month)).await;
    let words: Value = serde_json::from_str(include_str!(
        "../../../../attendance/domain/data/entry-words.json"
    ))
    .unwrap();
    let absent = words["words"]["absent"][0].as_str().unwrap();
    for who in shop.w.people {
        shop.record(who, &days[1..], "=").await;
        shop.record(who, &days[..1], absent).await;
    }
    shop.close_month(month).await;
    let (hr, person) = (shop.w.hr(), shop.w.people[0]);
    shop.reopened(month, async {
        let read = shop
            .w
            .store
            .person_month(&hr, person, month.to_string()[..7].into())
            .await;
        let day = read
            .unwrap()
            .days
            .into_iter()
            .find(|d| d.date == days[4])
            .unwrap();
        let void = VoidInput {
            reason: "WRONG_PERSON".into(),
            evidence: paper(),
        };
        let entry = day.entry.unwrap().id;
        shop.w
            .store
            .void_entry(&hr, &attendance::key(), entry, void)
            .await
            .unwrap();
    })
    .await;
    let run = shop.run(month, last_of(month)).await;
    // Until payroll's own close takes its next snapshot, the check only says that it will.
    assert_eq!(shop.stated(run).await, []);
    shop.calculate(run, 0).await;
    assert_eq!(shop.stated(run).await, [(true, "days_asked:1:1".into())]);
    shop.asks(run, "OPEN", &days[4..5]).await;

    // The way out: reopen the month, enter the day, lock it and calculate again.
    let voided = sqlx::query_scalar("SELECT id FROM attendance_entries WHERE kind = 'VOID'")
        .fetch_one(&shop.pool)
        .await
        .unwrap();
    let entered = shop.record_over(Some(voided), person, &days[4..5], "=");
    shop.reopened(month, entered).await;
    shop.calculate(run, 1).await;
    assert_eq!(shop.asked(run).await, []);
    shop.done(run, "submit", None).await;
}
