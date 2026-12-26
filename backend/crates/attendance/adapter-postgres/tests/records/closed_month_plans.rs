// SPDX-License-Identifier: LicenseRef-Proprietary
//! A closed month keeps its plan: schedule writes that would replan it are refused, so the
//! typed days in it keep their classification. A write that meets a close still running waits for it.

use std::collections::BTreeMap;

use console_attendance_application::calendar::{
    CrewInput, CrewMembersInput, HolidayInput, HolidayRetireInput,
};
use console_attendance_application::schedule::ReasonInput;
use console_attendance_domain::records::HOLIDAY;
use console_attendance_domain::schedule::{DayKind, Level};
use console_platform_db::lock_close_key;
use console_platform_test_support::overlap::overlap;
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration};

use super::closed_month::lock_september;
use super::save::{save, scheduled};
use super::support::{World, assign, code, future, key, office, seed, today};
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

/// A close of `month` for the first workplace, about to commit.
async fn closing(w: &World, month: Date) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut close = w.owner.begin().await.unwrap();
    lock_close_key(&mut close, w.org).await.unwrap();
    sqlx::query("INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) VALUES ($1, $2, $3, '{}', $4)")
        .bind(w.org).bind(month).bind(w.branches[0]).bind(w.admin).execute(close.as_mut()).await.unwrap();
    close
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_schedule_of_a_closed_month_is_not_cancelled(owner: PgPool) {
    let w = scheduled(owner).await;
    let hr = w.hr();
    let (nights, _) = w
        .store
        .create_pattern(&hr, &key(), office("nights"))
        .await
        .unwrap();
    let (crew, _) = w
        .store
        .create_crew(
            &hr,
            &key(),
            CrewInput {
                workplace_id: w.workplaces[0],
                name: "Night Crew".into(),
            },
        )
        .await
        .unwrap();
    // The third person leaves the workplace before its month is closed.
    seed(&w.owner, format!(
        "UPDATE employment_assignments SET workplace_id = '{}', valid_to = '{from}' WHERE employee_id = '{who}'; \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         VALUES ('{}', '{who}', '{}', '{}', '{from}', 'TRANSFER', '{}', gen_random_uuid())",
        w.workplaces[0], w.org, w.entity, w.workplaces[1], w.admin, who = w.people[2], from = future(),
    )).await;
    let mut layers = Vec::new();
    // The first person's from the closed month on, that of a crew nobody is in yet, one that ends
    // before the month, and the third person's.
    for (level, scope, from, to) in [
        (Level::Person, w.people[0], future(), None),
        (Level::Crew, crew.id, future(), None),
        (
            Level::Person,
            w.people[1],
            future() - Duration::days(1),
            Some(future()),
        ),
        (Level::Person, w.people[2], future(), None),
    ] {
        let mut layer = assign(level, scope, nights.id, from);
        layer.effective_to = to;
        let assigned = w.store.assign_schedule(&hr, &key(), layer).await.unwrap();
        layers.push(assigned.0.layers[0].id);
    }
    let joins = CrewMembersInput {
        employee_ids: vec![w.people[1]],
        valid_from: future() + Duration::days(9),
    };
    w.store
        .place_crew_members(&hr, crew.id, &key(), joins)
        .await
        .unwrap();
    let reason = || ReasonInput {
        reason: "no nights".into(),
    };
    let cancel = w.store.cancel_layer(&hr, layers[0], reason());
    let beside = overlap(&w.owner, closing(&w, future()).await, cancel, async {}).await;
    assert!(beside.overlapped, "the close was still judging its days");
    assert_eq!(code(beside.first), "schedule_month_closed");
    let of_crew = w.store.cancel_layer(&hr, layers[1], reason()).await;
    assert_eq!(code(of_crew), "schedule_month_closed");
    for layer in &layers[2..] {
        w.store.cancel_layer(&hr, *layer, reason()).await.unwrap();
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_holiday_stays_in_a_closed_month(owner: PgPool) {
    let w = scheduled(owner).await;
    let (hr, year) = (w.hr(), i16::try_from(today().year()).unwrap());
    let december = Date::from_calendar_date(today().year(), time::Month::December, 1).unwrap();
    let mut founding = Vec::new();
    // Another month of the same year is not the holiday's.
    for month in [12, 11] {
        let input = HolidayInput {
            name: "Founding day".into(),
            rule_kind: "YEARLY".into(),
            on_date: None,
            month: Some(month),
            day: Some(24),
            paid: true,
            scope_kind: "WORKPLACE".into(),
            scope_id: w.workplaces[0],
            basis_kind: "WORK_RULES".into(),
            basis_ref: "40".into(),
            start_year: year,
        };
        let made = w.store.create_holiday(&hr, &key(), input).await.unwrap();
        founding.push(made.0.id);
    }
    let retire = |id, from_year| {
        w.store
            .retire_holiday(&hr, id, HolidayRetireInput { from_year })
    };
    let beside = overlap(
        &w.owner,
        closing(&w, december).await,
        retire(founding[0], year),
        async {},
    )
    .await;
    assert!(beside.overlapped, "the close was still judging its days");
    assert_eq!(code(beside.first), "holiday_month_closed");
    let kept = retire(founding[0], year + 1).await.unwrap();
    assert_eq!(kept.end_year, Some(year));
    retire(founding[1], year).await.unwrap();
}
