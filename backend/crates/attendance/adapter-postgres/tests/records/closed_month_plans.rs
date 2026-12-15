// SPDX-License-Identifier: LicenseRef-Proprietary
//! A closed month keeps its plan: schedule writes that would replan it are refused, so the
//! typed days in it keep their classification.

use std::collections::BTreeMap;

use console_attendance_application::calendar::{CrewInput, CrewMembersInput};
use console_attendance_domain::records::HOLIDAY;
use console_attendance_domain::schedule::{DayKind, Level};
use sqlx::PgPool;
use time::macros::date;

use super::closed_month::lock_september;
use super::save::{save, scheduled};
use super::support::{World, assign, code, key, office};
use super::typed_buckets::{SEPT, TUE, buckets, by_field, entered, read};

async fn close_september(w: &World) {
    let lock = lock_september(w).await;
    sqlx::query("INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) VALUES ($1, '2026-09-01', '{}', $2, $3)")
        .bind(w.org).bind(w.admin).bind(lock).execute(&w.owner).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_month_keeps_its_typed_days_when_the_schedule_changes(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    let holiday = entered(&[(HOLIDAY, 480)]);
    store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                by_field(&w, 2, SEPT, holiday),
                by_field(&w, 2, TUE, holiday),
            ]),
        )
        .await
        .unwrap();
    close_september(&w).await;
    let (pattern, _) = store
        .create_pattern(&w.hr(), &key(), office("Seoul office"))
        .await
        .unwrap();
    // A schedule reaching the closed month is refused, so its days stay as closed.
    let into_closed = store
        .assign_schedule(
            &w.hr(),
            &key(),
            assign(Level::Workplace, w.workplaces[1], pattern.id, SEPT),
        )
        .await;
    assert_eq!(code(into_closed), "schedule_month_closed");
    // From the open month on, the planned work day reclassifies the typed holiday.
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
    let sept = read(&w, 2, SEPT).await;
    assert_eq!(sept.plan.kind, DayKind::NoSchedule);
    assert_eq!(buckets(&sept), BTreeMap::from([("holiday", 480)]));
    let oct = read(&w, 2, TUE).await;
    assert_eq!(oct.plan.kind, DayKind::Work);
    assert_eq!(buckets(&oct), BTreeMap::from([("plain", 480)]));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_crew_placement_reaching_a_closed_month_is_refused(owner: PgPool) {
    let w = scheduled(owner).await;
    let (crew, _) = w
        .store
        .create_crew(
            &w.hr(),
            &key(),
            CrewInput {
                workplace_id: w.workplaces[0],
                name: "Crew A".into(),
            },
        )
        .await
        .unwrap();
    close_september(&w).await;
    let place = |valid_from| CrewMembersInput {
        employee_ids: vec![w.people[0]],
        valid_from,
    };
    // A crew's schedule would replan the closed month from the placement on.
    let into_closed = w
        .store
        .place_crew_members(&w.hr(), crew.id, &key(), place(SEPT))
        .await;
    assert_eq!(code(into_closed), "schedule_month_closed");
    let placed = w
        .store
        .place_crew_members(&w.hr(), crew.id, &key(), place(date!(2026 - 10 - 01)))
        .await
        .unwrap();
    assert_eq!(placed.members.len(), 1);
}
