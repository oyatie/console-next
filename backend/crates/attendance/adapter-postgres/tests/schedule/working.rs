// SPDX-License-Identifier: LicenseRef-Proprietary
//! A shop whose people each have a plan of their own: its month says how many of them work on
//! each day, though the shop itself has no schedule.

use super::support::{World, assign, future, key, office, seed, world};

use std::collections::BTreeMap;

use console_attendance_domain::schedule::{DayKind, Level};
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

fn month() -> String {
    future().to_string()[..7].to_owned()
}

async fn working(w: &World, level: Level, id: Uuid) -> BTreeMap<Date, Option<i64>> {
    let read = w
        .store
        .schedule_calendar(&w.hr(), level, id, month())
        .await
        .unwrap();
    assert!(read.days.iter().all(|d| d.kind == DayKind::NoSchedule));
    read.days.iter().map(|d| (d.date, d.working)).collect()
}

/// The days the person's own calendar has them at work.
async fn at_work(w: &World, person: Uuid) -> Vec<Date> {
    let read = w
        .store
        .schedule_calendar(&w.hr(), Level::Person, person, month())
        .await
        .unwrap();
    assert!(read.days.iter().all(|d| d.working.is_none()));
    read.days
        .iter()
        .filter(|d| d.kind == DayKind::Work || d.holiday_work)
        .map(|d| d.date)
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_shop_counts_the_people_its_peoples_own_plans_have_at_work(owner: PgPool) {
    let w = world(owner).await;
    let [early, late, _] = w.people;
    let [shop, office_without_plans] = w.workplaces;
    let (p, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("Office"))
        .await
        .unwrap();
    // The second person's plan starts in the second week, and they leave after the third.
    let left = future() + Duration::days(20);
    for (person, from) in [(early, future()), (late, future() + Duration::days(7))] {
        w.store
            .assign_schedule(&w.hr(), &key(), assign(Level::Person, person, p.id, from))
            .await
            .unwrap();
    }
    seed(
        &w.owner,
        format!("UPDATE employees SET exit_on = '{left}' WHERE id = '{late}'"),
    )
    .await;

    let (first, second) = (at_work(&w, early).await, at_work(&w, late).await);
    // A day both work, on which the first is on annual leave.
    let leave = *second.iter().find(|d| first.contains(d)).unwrap();
    let (org, branch, admin) = (w.org, w.branches[0], w.admin);
    seed(&w.owner, format!(
        "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
         VALUES ('{org}','{branch}',gen_random_uuid(),'{early}','annual',1,'{leave}','{leave}','approved','{admin}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],1)"
    ))
    .await;

    let seen = working(&w, Level::Workplace, shop).await;
    for (day, count) in &seen {
        let expected =
            i64::from(first.contains(day) && *day != leave) + i64::from(second.contains(day));
        assert_eq!(*count, Some(expected), "{day}");
    }
    let counts: Vec<_> = seen.values().flatten().collect();
    assert!([0, 1, 2].iter().all(|n| counts.contains(&n)));
    // Their team, the department over it and the company count the same people.
    assert_eq!(working(&w, Level::Department, w.team).await, seen);
    assert_eq!(working(&w, Level::Department, w.dept).await, seen);
    assert_eq!(working(&w, Level::LegalEntity, w.entity).await, seen);

    // Where nobody has a plan there is nothing to count.
    let none = working(&w, Level::Workplace, office_without_plans).await;
    assert!(none.values().all(Option::is_none));
}
