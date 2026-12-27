// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody who starts later or has left is opened as of the days they work here, and has no
//! schedule on any other.

use super::support::{World, assign, future, key, office, refused, seed, world};

use console_attendance_application::schedule::{ReasonInput, ScheduleCalendar};
use console_attendance_domain::schedule::{DayKind, Level};
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

fn month(date: Date) -> String {
    date.to_string()[..7].to_owned()
}

/// The office pattern for the first two people's department since 2020.
async fn scheduled(owner: PgPool) -> (World, Uuid) {
    let w = world(owner).await;
    let (p, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("Office"))
        .await
        .unwrap();
    let from = Date::from_calendar_date(2020, time::Month::January, 1).unwrap();
    let team = assign(Level::Department, w.team, p.id, from);
    w.store
        .assign_schedule(&w.hr(), &key(), team)
        .await
        .unwrap();
    (w, p.id)
}

async fn calendar(w: &World, person: Uuid, at: Date) -> ScheduleCalendar {
    w.store
        .schedule_calendar(&w.hr(), Level::Person, person, month(at))
        .await
        .unwrap()
}

/// The month's days that are planned, checked to be at work somewhere among them.
fn span(c: &ScheduleCalendar) -> (Date, Date) {
    assert!(c.days.iter().any(|d| d.kind == DayKind::Work));
    (c.days[0].date, c.days.last().unwrap().date)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_is_opened_before_they_start_as_of_their_first_day(owner: PgPool) {
    let (w, pattern) = scheduled(owner).await;
    let person = w.people[0];
    let start = future() + Duration::days(3);
    seed(&w.owner, format!(
        "UPDATE employees SET hire_date = '{start}', hire_on = '{start}' WHERE id = '{person}'; \
         UPDATE employment_assignments SET valid_from = '{start}' WHERE employee_id = '{person}'",
    ))
    .await;

    let own = calendar(&w, person, start).await;
    let last = start
        .replace_day(start.month().length(start.year()))
        .unwrap();
    assert_eq!(span(&own), (start, last));
    // Its schedule is their department's, told for the first day.
    let wins = |c: &ScheduleCalendar| c.stack.iter().find(|e| e.wins).map(|e| e.level);
    assert_eq!(wins(&own), Some(Level::Department));

    // The month before has no day of theirs, but opens and says the same.
    let before = calendar(&w, person, start - Duration::days(20)).await;
    assert_eq!(
        (before.days.len(), wins(&before)),
        (0, Some(Level::Department))
    );

    // Neither does the branch they will not work at see them.
    let hidden = w
        .store
        .schedule_calendar(&w.seoul_hr(), Level::Person, person, month(start))
        .await;
    assert_eq!(refused(hidden.unwrap_err()), "forbidden");

    // What is planned for them is listed and can be taken back before they come.
    let theirs = assign(Level::Person, person, pattern, start);
    w.store
        .assign_schedule(&w.hr(), &key(), theirs)
        .await
        .unwrap();
    let list = w.store.list_layers(&w.hr(), Level::Person, person).await;
    let layers = list.unwrap().items;
    assert_eq!(layers.len(), 1);
    let reason = ReasonInput {
        reason: "comes later".into(),
    };
    w.store
        .cancel_layer(&w.hr(), layers[0].id, reason)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_who_left_has_no_schedule_after_the_last_day(owner: PgPool) {
    let (w, _) = scheduled(owner).await;
    let person = w.people[0];
    // The seventh of a month long over.
    let left = Date::from_calendar_date(2026, time::Month::October, 7).unwrap();
    seed(&w.owner, format!(
        "UPDATE employees SET employment_status = 'EXITED', exit_on = '{left}' WHERE id = '{person}'"
    ))
    .await;
    let own = calendar(&w, person, left).await;
    assert_eq!(span(&own), (left.replace_day(1).unwrap(), left));
    assert!(own.stack.iter().any(|e| e.wins));
    let list = w.store.list_layers(&w.hr(), Level::Person, person).await;
    assert_eq!(list.unwrap().items.len(), 0);

    let after = month(left + Duration::days(30));
    let gone = w
        .store
        .schedule_calendar(&w.hr(), Level::Person, person, after)
        .await;
    assert_eq!(refused(gone.unwrap_err()), "scope_not_found");
}
