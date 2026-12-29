// SPDX-License-Identifier: LicenseRef-Proprietary
//! HR keeps the record of a day that the person clocked past after the close: no hours change, the
//! month stays closed, and the decision holds for the clock events it was made on and no later one.
use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_application::own_month::OwnKept;
use console_attendance_application::records::{KeepDay, KeepInput};
use console_attendance_application::records_read::DayRead;
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::after_close::{MONDAY, at, board, clock_difference, later, locked_on_monday};
use super::own_month::{linked, on, read, record, unlink_hr};
use super::own_uncounted::clocks;
use super::save::cell;
use super::support::{TestReads, World, second_holder, seed};

pub(super) async fn day(w: &World, date: Date) -> DayRead {
    let hr = w.hr();
    let month = w.store.person_month(&hr, w.people[0], "2026-09".into());
    let mut days = month.await.unwrap().days.into_iter();
    days.find(|d| d.date == date).unwrap()
}

/// What HR decides on: the record of the day and the last clock event as it is read now.
async fn asked(w: &World, date: Date) -> KeepDay {
    let late = day(w, date).await.clock_difference.unwrap();
    KeepDay {
        entry_id: late.entry_id.unwrap(),
        clocked_at: late.clocked_at,
    }
}

async fn keep(w: &World, days: Vec<KeepDay>, keep: bool) -> Result<usize, ScheduleStoreError> {
    w.store
        .keep_records(&w.hr(), KeepInput { days, keep })
        .await
}

fn code(result: Result<usize, ScheduleStoreError>) -> &'static str {
    match result.unwrap_err() {
        ScheduleStoreError::Forbidden => "forbidden",
        ScheduleStoreError::Invalid(code)
        | ScheduleStoreError::Conflict(code)
        | ScheduleStoreError::NotFound(code) => code,
        other => panic!("{other:?}"),
    }
}

/// Two days recorded as planned before the month was locked, and clocked until 21:00 after it.
pub(super) async fn left_late(w: &World) -> Uuid {
    let days = [MONDAY, later(1)];
    record(w, days.map(|day| cell(w, 0, day, "=")).to_vec()).await;
    let lock = locked_on_monday(w).await;
    seed(
        &w.owner,
        "UPDATE attendance_entries SET created_at='2026-09-28 07:00+09'".into(),
    )
    .await;
    for day in days {
        clocks(w, 0, day, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1260)]).await;
    }
    lock
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_kept_record_answers_the_day_until_the_person_clocks_again(owner: PgPool) {
    let (w, me) = linked(owner).await;
    unlink_hr(&w).await;
    left_late(&w).await;
    let person = w.people[0];
    let late = |date, minute, out| {
        (
            person,
            date,
            clock_difference(date, minute, true, Some(out)),
        )
    };
    let marked = [late(MONDAY, 1260, 180), late(later(1), 1260, 180)];
    assert_eq!(board(&w).await.1, marked);

    let both = vec![asked(&w, MONDAY).await, asked(&w, later(1)).await];
    assert_eq!(keep(&w, both.clone(), true).await.unwrap(), 2);
    let (grid, marked) = board(&w).await;
    assert_eq!(
        (grid.summary.unwrap().clock_difference_days, marked),
        (0, vec![])
    );
    let kept = day(&w, MONDAY).await;
    let decided = kept.kept.unwrap();
    assert_eq!(kept.clock_difference, None);
    assert_eq!(kept.clock.unwrap().out_minutes, Some(1260));
    let named = (decided.clocked_at, decided.left_out_minutes);
    assert_eq!(named, (both[0].clocked_at, Some(180)));
    assert!(!decided.by_name.is_empty());
    let own = read(&w, me, "2026-09").await;
    let own = on(&own, MONDAY);
    assert_eq!(
        (own.waits_for_hr, own.kept, own.clock.is_some()),
        (
            false,
            Some(OwnKept {
                left_out_minutes: Some(180)
            }),
            true
        )
    );
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM attendance_entries")
        .fetch_one(&w.owner)
        .await
        .unwrap();
    assert_eq!(entries, 2, "no record changes");

    assert_eq!(
        keep(&w, both.clone(), true).await.unwrap(),
        0,
        "a repeated request"
    );
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 1290), ("CLOCK_OUT", 1320)]).await;
    assert_eq!(board(&w).await.1, [late(MONDAY, 1320, 210)]);
    assert_eq!(
        code(keep(&w, both.clone(), true).await),
        "late_clock_changed"
    );
    assert_eq!(keep(&w, vec![both[1]], false).await.unwrap(), 1);
    let marked = [late(MONDAY, 1320, 210), late(later(1), 1260, 180)];
    assert_eq!(
        board(&w).await.1,
        marked,
        "taken back, the day is asked about again"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_record_is_kept_by_whoever_may_correct_it_and_all_or_none(owner: PgPool) {
    let (w, _) = linked(owner).await;
    let hr = w.hr();
    unlink_hr(&w).await;
    left_late(&w).await;
    let day = asked(&w, MONDAY).await;
    let unknown = KeepDay {
        entry_id: Uuid::new_v4(),
        ..day
    };
    let earlier = KeepDay {
        clocked_at: at(MONDAY, 1080),
        ..day
    };
    assert_eq!(code(keep(&w, vec![], true).await), "nothing_to_save");
    assert_eq!(
        code(keep(&w, vec![day, unknown], true).await),
        "entry_not_found"
    );
    assert_eq!(
        code(keep(&w, vec![day, earlier], true).await),
        "late_clock_changed"
    );
    let input = KeepInput {
        days: vec![day],
        keep: true,
    };
    let elsewhere = w.store.keep_records(&w.seoul_hr(), input).await;
    assert_eq!(code(elsewhere), "forbidden");
    let own = format!(
        "UPDATE users SET employee_id=NULL WHERE employee_id='{person}'; \
         UPDATE users SET employee_id='{person}' WHERE id='{}'",
        hr.user_id,
        person = w.people[0]
    );
    seed(&w.owner, own).await;
    let second = second_holder(&w).await;
    assert_eq!(code(keep(&w, vec![day], true).await), "own_row");
    let reviews = "SELECT count(*) FROM audit_events WHERE action = 'authz.own_record.break_glass' AND after_snap->'review_required' = 'true'";
    let counted = async |sql: &'static str| -> i64 {
        let count = sqlx::query_scalar(sql).fetch_one(&w.owner);
        count.await.unwrap()
    };
    let kept = "SELECT count(*) FROM attendance_kept_records";
    assert_eq!((counted(kept).await, counted(reviews).await), (0, 0));

    // Where nobody else may decide it, the person does, and each decision asks for a review.
    let leaves = format!("UPDATE users SET is_active = false WHERE id = '{second}'");
    seed(&w.owner, leaves).await;
    for (as_it_is, decided) in [(true, 1), (true, 0), (false, 1)] {
        assert_eq!(keep(&w, vec![day], as_it_is).await.unwrap(), decided);
    }
    assert_eq!((counted(kept).await, counted(reviews).await), (2, 2));
}
