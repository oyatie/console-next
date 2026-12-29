// SPDX-License-Identifier: LicenseRef-Proprietary
//! A shop whose people each have a plan of their own: its month says how many of them work on
//! each day and in which hours, though the shop itself has no schedule.

use super::support::{World, assign, future, key, office, seed, world};

use std::collections::BTreeMap;

use console_attendance_adapter_postgres::PgAttendanceStore;
use console_attendance_application::schedule::{PatternInput, ShiftPeople};
use console_attendance_domain::schedule::{DayKind, Level};
use console_platform_test_support::runtime_role_pool;
use serde_json::json;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

fn month() -> String {
    future().to_string()[..7].to_owned()
}

type Seen = (Option<i64>, Vec<ShiftPeople>);

async fn working(w: &World, level: Level, id: Uuid) -> BTreeMap<Date, Seen> {
    let read = w
        .store
        .schedule_calendar(&w.hr(), level, id, month())
        .await
        .unwrap();
    assert!(read.days.iter().all(|d| d.kind == DayKind::NoSchedule));
    let days = read.days.into_iter();
    days.map(|d| (d.date, (d.working, d.shifts))).collect()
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
    let evening = json!({"kind": "WORK", "shift": {"start": 900, "end": 1380, "breaks": [{"start": 1140, "end": 1200}]}});
    let mut days = vec![evening; 5];
    days.extend([
        json!({"kind": "REST_DAY"}),
        json!({"kind": "WEEKLY_HOLIDAY"}),
    ]);
    let evenings = PatternInput {
        days: Some(json!(days)),
        ..office("Evenings")
    };
    let (e, _) = w
        .store
        .create_pattern(&w.hr(), &key(), evenings)
        .await
        .unwrap();
    // The second person's plan starts in the second week, and they leave after the third.
    let left = future() + Duration::days(20);
    let second_week = future() + Duration::days(7);
    for (person, plan, from) in [(early, p.id, future()), (late, e.id, second_week)] {
        w.store
            .assign_schedule(&w.hr(), &key(), assign(Level::Person, person, plan, from))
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
    let hours = |start, end| ShiftPeople {
        start,
        end,
        people: 1,
    };
    for (day, (count, shifts)) in &seen {
        let mut expected = Vec::new();
        expected.extend((first.contains(day) && *day != leave).then(|| hours(540, 1080)));
        expected.extend(second.contains(day).then(|| hours(900, 1380)));
        assert_eq!(*shifts, expected, "{day}");
        assert_eq!(*count, i64::try_from(expected.len()).ok(), "{day}");
    }
    let counts: Vec<_> = seen.values().filter_map(|(count, _)| *count).collect();
    assert!([0, 1, 2].iter().all(|n| counts.contains(n)));
    // Their team, the department over it and the company count the same people.
    assert_eq!(working(&w, Level::Department, w.team).await, seen);
    assert_eq!(working(&w, Level::Department, w.dept).await, seen);
    assert_eq!(working(&w, Level::LegalEntity, w.entity).await, seen);

    // Where nobody has a plan there is nothing to count.
    let none = working(&w, Level::Workplace, office_without_plans).await;
    assert!(
        none.values()
            .all(|(count, shifts)| count.is_none() && shifts.is_empty())
    );
}

/// A connection keeps a query's plan from its sixth run on, for any people and any days. For the people of a company
/// and their departments that plan is the slow one, so no connection may keep it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_connection_keeps_a_plan_for_the_people_of_a_month(owner: PgPool) {
    let w = world(owner).await;
    let pool = runtime_role_pool(&w.owner).await;
    let store = PgAttendanceStore::new(pool.clone());
    store
        .schedule_calendar(&w.hr(), Level::Workplace, w.workplaces[0], month())
        .await
        .unwrap();
    let mut held = Vec::new();
    let mut read = false;
    for _ in 0..pool.size() {
        let mut connection = pool.acquire().await.unwrap();
        let kept: Vec<String> = sqlx::query_scalar("SELECT statement FROM pg_prepared_statements")
            .persistent(false)
            .fetch_all(&mut *connection)
            .await
            .unwrap();
        read |= kept
            .iter()
            .any(|sql| sql.starts_with("SELECT DISTINCT employee_id FROM employment_assignments"));
        for table in [
            "employee_department_spans",
            "LEFT JOIN LATERAL (SELECT x.workplace_id",
            "leave_requests",
        ] {
            assert!(!kept.iter().any(|sql| sql.contains(table)), "{table}");
        }
        held.push(connection);
    }
    assert!(read, "one of these connections counted the people");
}
