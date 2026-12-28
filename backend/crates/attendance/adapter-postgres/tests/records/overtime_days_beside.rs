// SPDX-License-Identifier: LicenseRef-Proprietary
//! The press on a day that carries another decision or another record since: a refusal in
//! advance, a correction, an approval by the clock.

use console_attendance_application::overtime::DayLeftOut;
use sqlx::PgPool;
use time::Date;

use super::declared::{THU, TUE, WED, allow, day};
use super::overtime_days::{decide, is_the_second_person, left_out, receipt, seen, type_in, world};
use super::save::{cell, save};
use super::support::{World, key};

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
