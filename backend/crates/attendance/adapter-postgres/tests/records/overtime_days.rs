// SPDX-License-Identifier: LicenseRef-Proprietary
//! One press over many person-days: open minutes approved together, taken back together, and
//! every day that is not decided is named with its reason.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_application::overtime::{
    DayLeftOut, OvertimeAction, OvertimeDay, OvertimeDayLeftOut, OvertimeDaysAction,
    OvertimeDaysInput, OvertimeDaysReceipt, OvertimeDecisionInput,
};
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

use super::declared::{THU, TUE, WED, allow, day, only};
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, key, rows, today};

async fn world(owner: PgPool) -> World {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    w
}

/// Makes the caller the second person, so the first and the third are theirs to decide.
async fn is_the_second_person(w: &World) {
    // rls-arming: ok owner links the account to the second person's employee record.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[1])
        .bind(w.org)
        .bind(w.admin)
        .execute(&w.owner)
        .await
        .unwrap();
}

async fn type_in(w: &World, cells: &[(usize, Date, &str)]) {
    let cells = cells.iter().map(|(who, d, v)| cell(w, *who, *d, v));
    w.store
        .save_entries(&w.hr(), &key(), save(cells.collect()))
        .await
        .unwrap();
    is_the_second_person(w).await;
}

/// The days as a reader of the month table sees them now, with their open minutes.
async fn seen(w: &World, days: &[(usize, Date)]) -> Vec<OvertimeDay> {
    let mut out = Vec::new();
    for (who, date) in days {
        let (minutes, _, _, entry_id) = day(w, *who, *date).await;
        out.push(OvertimeDay {
            employee_id: w.people[*who],
            work_date: *date,
            entry_id,
            minutes,
        });
    }
    out
}

fn press(undo: bool, days: &[OvertimeDay]) -> OvertimeDaysInput {
    OvertimeDaysInput {
        action: OvertimeDaysAction::PostApproved,
        undo,
        days: days.to_vec(),
    }
}

async fn decide(
    w: &World,
    undo: bool,
    days: &[OvertimeDay],
) -> Result<OvertimeDaysReceipt, ScheduleStoreError> {
    w.store
        .decide_overtime_days(&w.hr(), &key(), press(undo, days), allow)
        .await
}

fn left_out(w: &World, who: usize, work_date: Date, reason: DayLeftOut) -> OvertimeDayLeftOut {
    OvertimeDayLeftOut {
        employee_id: w.people[who],
        work_date,
        reason,
    }
}

fn receipt(days: u32, minutes: u32) -> OvertimeDaysReceipt {
    OvertimeDaysReceipt {
        days,
        minutes,
        left_out: vec![],
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_press_approves_clock_times_and_typed_hours_and_the_undo_opens_them_again(
    owner: PgPool,
) {
    let w = world(owner).await;
    type_in(&w, &[(0, TUE, "8-20"), (0, WED, "8h+2")]).await;
    let days = seen(&w, &[(0, TUE), (0, WED)]).await;
    assert_eq!((days[0].minutes, days[1].minutes), (180, 120));

    let done = decide(&w, false, &days).await.unwrap();
    assert_eq!(done, receipt(2, 300));
    for (d, approved) in [(TUE, 180), (WED, 120)] {
        let (open, counted, _, _) = day(&w, 0, d).await;
        assert_eq!((open, counted), (0, approved));
    }
    // Before and after the plan are two windows of one day.
    assert_eq!(rows(&w, "attendance_overtime_approvals").await, 2);
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'attendance.overtime.decide' AND org_id = $1",
    )
    .bind(w.org)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(events, 1);

    let back = decide(&w, true, &days).await.unwrap();
    assert_eq!(back, receipt(2, 300));
    assert_eq!(day(&w, 0, TUE).await.0, 180);
    assert_eq!(day(&w, 0, WED).await.0, 120);

    // Nothing is left to take back, and the day can be approved again.
    let none = decide(&w, true, &days).await.unwrap();
    assert_eq!(none.left_out.len(), 2);
    let again = decide(&w, false, &days).await.unwrap();
    assert_eq!(again, done);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_that_is_not_decided_is_named_and_the_rest_is_decided(owner: PgPool) {
    let w = world(owner).await;
    let earlier = date!(2026 - 09 - 08);
    type_in(
        &w,
        &[
            (0, TUE, "9-20"),
            (0, WED, "9-20"),
            (0, THU, "9-20"),
            (0, earlier, "9-20"),
            (1, TUE, "9-20"),
            (2, TUE, "9-20"),
        ],
    )
    .await;
    let mut days = seen(&w, &[(0, TUE), (0, WED), (0, THU), (1, TUE), (2, TUE)]).await;
    // Read before someone else corrected Wednesday, and with other minutes for Thursday.
    days[1].entry_id = Uuid::new_v4();
    days[2].minutes = 60;
    // At the other workplace, which has no schedule.
    days[4].minutes = 120;
    let closed = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-09".into())
        .await
        .unwrap();
    let entry = closed.days.iter().find(|d| d.date == earlier).unwrap();
    days.push(OvertimeDay {
        employee_id: w.people[0],
        work_date: earlier,
        entry_id: entry.entry.as_ref().unwrap().id,
        minutes: entry.recognition.excess_open,
    });
    sqlx::query("INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, branch_id) VALUES ($1, '2026-09-01', '{}', $2, $3)")
        .bind(w.org)
        .bind(w.admin)
        .bind(w.branches[0])
        .execute(&w.owner)
        .await
        .unwrap();

    let done = w
        .store
        .decide_overtime_days(&w.hr(), &key(), press(false, &days), only(w.workplaces[0]))
        .await
        .unwrap();
    assert_eq!(
        done,
        OvertimeDaysReceipt {
            days: 1,
            minutes: 120,
            left_out: vec![
                left_out(&w, 0, WED, DayLeftOut::Corrected),
                left_out(&w, 0, THU, DayLeftOut::Changed),
                left_out(&w, 1, TUE, DayLeftOut::Own),
                left_out(&w, 2, TUE, DayLeftOut::NotAllowed),
                left_out(&w, 0, earlier, DayLeftOut::MonthClosed),
            ],
        }
    );
    assert_eq!(day(&w, 0, TUE).await.0, 0);
    assert_eq!(rows(&w, "attendance_overtime_approvals").await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn work_that_still_goes_on_is_not_decided(owner: PgPool) {
    let w = world(owner).await;
    let today = today();
    let mut round_the_clock = cell(&w, 0, today, "0-24");
    round_the_clock.long_span_confirmed = true;
    w.store
        .save_entries(&w.hr(), &key(), save(vec![round_the_clock]))
        .await
        .unwrap();
    is_the_second_person(&w).await;
    let month = format!("{}-{:02}", today.year(), u8::from(today.month()));
    let read = w
        .store
        .person_month(&w.hr(), w.people[0], month)
        .await
        .unwrap();
    let day = read.days.iter().find(|d| d.date == today).unwrap();
    let days = [OvertimeDay {
        employee_id: w.people[0],
        work_date: today,
        entry_id: day.entry.as_ref().unwrap().id,
        minutes: day.recognition.excess_open,
    }];
    let done = decide(&w, false, &days).await.unwrap();
    assert_eq!(
        done.left_out,
        vec![left_out(&w, 0, today, DayLeftOut::NotOver)]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_press_sent_again_gives_the_same_receipt_and_stores_nothing_new(owner: PgPool) {
    let w = world(owner).await;
    type_in(&w, &[(0, TUE, "8-20"), (0, WED, "8h+2")]).await;
    let days = seen(&w, &[(0, TUE), (0, WED)]).await;
    let (hr, one) = (w.hr(), key());
    let send = |days: &[OvertimeDay]| {
        let input = press(false, days);
        w.store.decide_overtime_days(&hr, &one, input, allow)
    };
    let first = send(&days).await.unwrap();
    assert_eq!(send(&days).await.unwrap(), first);
    assert_eq!(rows(&w, "attendance_overtime_approvals").await, 2);
    assert_eq!(rows(&w, "attendance_declared_overtime_approvals").await, 1);
    assert!(matches!(
        send(&days[..1]).await,
        Err(ScheduleStoreError::Conflict("idempotency_key_reused"))
    ));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_undo_takes_back_the_last_press_and_leaves_an_earlier_approval(owner: PgPool) {
    let w = world(owner).await;
    type_in(&w, &[(0, TUE, "9-20")]).await;
    let first_hour = OvertimeDecisionInput {
        work_date: TUE,
        from_minutes: 1080,
        to_minutes: 1140,
        reason: "Signed shift evidence".to_owned(),
        action: OvertimeAction::PostApproved,
        non_work: None,
        cancels_id: None,
    };
    w.store
        .decide_overtime(&w.hr(), w.people[0], &key(), first_hour, allow)
        .await
        .unwrap();
    let rest = seen(&w, &[(0, TUE)]).await;
    assert_eq!(rest[0].minutes, 60);
    decide(&w, false, &rest).await.unwrap();
    assert_eq!(day(&w, 0, TUE).await.1, 120);

    let back = decide(&w, true, &rest).await.unwrap();
    assert_eq!(back, receipt(1, 60));
    let (open, approved, _, _) = day(&w, 0, TUE).await;
    assert_eq!((open, approved), (60, 60));

    // Minutes that no number of approvals makes up are not taken back.
    let mut half = rest.clone();
    half[0].minutes = 30;
    let refused = decide(&w, true, &half).await.unwrap();
    assert_eq!(
        refused.left_out,
        vec![left_out(&w, 0, TUE, DayLeftOut::Changed)]
    );
}

/// Refuses an hour before it is worked, as an approver does with an application.
async fn refuse(w: &World, date: Date, from: i32, to: i32) {
    // rls-arming: ok owner seeds a decision dated before the shift, which cannot be recorded now.
    sqlx::query(
        "INSERT INTO attendance_overtime_approvals (org_id, employee_id, work_date, from_minutes, to_minutes, approver_employee_id, \
         method_code, evidence, recorded_by, recorded_at, decision_kind, decision_reason, idempotency_key, request_fingerprint) \
         VALUES ($1, $2, $3, $4, $5, $6, 'IN_APP', '[]', $7, '2026-10-05T01:00:00Z', 'PRIOR_REJECTED', 'No work order', $8, repeat('a', 64))",
    )
    .bind(w.org)
    .bind(w.people[0])
    .bind(date)
    .bind(from)
    .bind(to)
    .bind(w.people[1])
    .bind(w.admin)
    .bind(format!("refused-{date}"))
    .execute(&w.owner)
    .await
    .unwrap();
}

/// What was refused before it was worked stays open and held: approving it takes a decision that
/// looks at the refusal. Work outside the refused time is an ordinary day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_with_overtime_refused_in_advance_is_left_out(owner: PgPool) {
    let w = world(owner).await;
    type_in(&w, &[(0, TUE, "9-20"), (0, WED, "8h+2"), (0, THU, "8-18")]).await;
    for date in [TUE, WED, THU] {
        refuse(&w, date, 1080, 1140).await;
    }
    let days = seen(&w, &[(0, TUE), (0, WED), (0, THU)]).await;
    let open: Vec<u32> = days.iter().map(|d| d.minutes).collect();
    assert_eq!(open, [120, 120, 60]);
    let done = decide(&w, false, &days).await.unwrap();
    assert_eq!(
        done.left_out,
        vec![
            left_out(&w, 0, TUE, DayLeftOut::Refused),
            left_out(&w, 0, WED, DayLeftOut::Refused),
        ]
    );
    assert_eq!((done.days, done.minutes), (1, 60));
    assert_eq!(day(&w, 0, TUE).await.0, 120);
    assert_eq!(day(&w, 0, WED).await.0, 120);
}

/// Typed hours are approved as that entry: once it is corrected there is nothing of it to take
/// back, and the answer says that the record is another one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_undo_after_a_correction_names_the_corrected_record(owner: PgPool) {
    let w = world(owner).await;
    type_in(&w, &[(0, WED, "8h+2")]).await;
    let days = seen(&w, &[(0, WED)]).await;
    decide(&w, false, &days).await.unwrap();
    let mut again = cell(&w, 0, WED, "8h+3");
    again.base_entry_id = Some(days[0].entry_id);
    w.store
        .save_entries(&w.hr(), &key(), save(vec![again]))
        .await
        .unwrap();
    let back = decide(&w, true, &days).await.unwrap();
    assert_eq!(
        back.left_out,
        vec![left_out(&w, 0, WED, DayLeftOut::Corrected)]
    );
    assert_eq!(day(&w, 0, WED).await.0, 180);
}

/// Approved by the clock, then corrected to typed hours: the approval counts on, so the day still
/// offers to take it back, and that works however much of it the typed overtime uses.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_by_the_clock_is_taken_back_from_a_day_typed_as_hours_since(owner: PgPool) {
    let w = world(owner).await;
    type_in(&w, &[(0, TUE, "8-20"), (0, WED, "8-20")]).await;
    let days = seen(&w, &[(0, TUE), (0, WED)]).await;
    decide(&w, false, &days).await.unwrap();
    let corrected = [(TUE, "8h+4"), (WED, "8h+1")].iter().zip(&days);
    let cells = corrected.map(|((date, value), was)| {
        let mut typed = cell(&w, 0, *date, value);
        typed.base_entry_id = Some(was.entry_id);
        typed
    });
    let cells = cells.collect();
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    let mut now = seen(&w, &[(0, TUE), (0, WED)]).await;
    for (day_now, counted) in now.iter_mut().zip([180, 60]) {
        assert_eq!(day(&w, 0, day_now.work_date).await.1, counted);
        day_now.minutes = counted;
    }
    assert_eq!(decide(&w, true, &now).await.unwrap(), receipt(2, 240));
    assert_eq!(day(&w, 0, TUE).await.0, 240);
    assert_eq!(day(&w, 0, WED).await.0, 60);
}

/// Hours typed by an approver are approved as typed, but never over a refusal.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approver_who_types_over_a_refusal_approves_nothing(owner: PgPool) {
    let w = world(owner).await;
    is_the_second_person(&w).await;
    refuse(&w, WED, 1080, 1140).await;
    let cells = vec![cell(&w, 0, WED, "8h+3")];
    w.store
        .save_entries_approving(&w.hr(), &key(), save(cells), allow)
        .await
        .unwrap();
    let (open, approved, _, _) = day(&w, 0, WED).await;
    assert_eq!((open, approved), (180, 0));
}
