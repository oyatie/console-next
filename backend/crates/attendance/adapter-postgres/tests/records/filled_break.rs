// SPDX-License-Identifier: LicenseRef-Proprietary
//! The break a save fills in on a day with no schedule gives way to the schedule's breaks
//! once a schedule is assigned to the day.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_domain::records::Mark;
use console_attendance_domain::schedule::{DayKind, Level};
use sqlx::PgPool;
use time::macros::date;

use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, key, office};
use super::typed_buckets::{TUE, read};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_filled_break_gives_way_to_the_breaks_of_a_schedule_assigned_later(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 2, TUE, "9-18")]))
        .await
        .unwrap();
    let before = read(&w, 2, TUE).await;
    assert_eq!(before.plan.kind, DayKind::NoSchedule);
    let shown = before.entry.as_ref().unwrap();
    assert_eq!((shown.break_minutes, shown.break_added), (Some(60), true));
    assert_eq!(before.recognition.recognised, 480);
    assert_eq!(history_break(&w).await, Some(60));
    let (pattern, _) = store
        .create_pattern(&w.hr(), &key(), office("Seoul office"))
        .await
        .unwrap();
    store
        .assign_schedule(
            &w.hr(),
            &key(),
            assign(
                Level::Workplace,
                w.workplaces[1],
                pattern.id,
                date!(2026 - 10 - 01),
            ),
        )
        .await
        .unwrap();
    // The schedule's lunch is the break now: the day is its shift, nothing open or missing.
    let after = read(&w, 2, TUE).await;
    assert_eq!(after.plan.kind, DayKind::Work);
    let r = &after.recognition;
    assert_eq!(
        (r.recognised, r.excess_open, r.away, r.late_in, r.early_out),
        (480, 0, 0, 0, 0)
    );
    assert_eq!(after.entry.as_ref().unwrap().break_minutes, None);
    assert!(!after.marks.contains(&Mark::UnapprovedExcess));
    // The month's history and a save's conflict show the entry as the day does.
    assert_eq!(history_break(&w).await, None);
    let stale = store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 2, TUE, "9-17")]))
        .await;
    let Err(ScheduleStoreError::EntryConflict(conflicts)) = stale else {
        panic!("a stale save conflicts: {stale:?}");
    };
    assert_eq!(conflicts[0].current.as_ref().unwrap().break_minutes, None);
}

/// Times sent again without a break get the break that is due then, not the one added before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_changed_end_gets_the_break_due_for_the_new_times(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    let mut first = cell(&w, 2, TUE, "9-13");
    for (value, added) in [("9-13", 30), ("9:00-18:00", 60), ("9:00-13:30", 30)] {
        first.value = value.into();
        store
            .save_entries(&w.hr(), &key(), save(vec![first.clone()]))
            .await
            .unwrap();
        let entry = read(&w, 2, TUE).await.entry.unwrap();
        assert_eq!(
            (entry.break_minutes, entry.break_added),
            (Some(added), true),
            "{value}"
        );
        first.base_entry_id = Some(entry.id);
    }
}

/// The break the month's history shows on the day's entry.
async fn history_break(w: &World) -> Option<u16> {
    let month = w
        .store
        .person_month(&w.hr(), w.people[2], "2026-10".into())
        .await
        .unwrap();
    month
        .history
        .iter()
        .find(|h| h.date == TUE)
        .unwrap()
        .entry
        .break_minutes
}
