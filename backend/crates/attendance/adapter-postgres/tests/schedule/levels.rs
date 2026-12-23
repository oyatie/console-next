// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every kind of pattern at every level a schedule is given at, read back as the days of the
//! people it reaches: the nearest level decides, whatever was given last.

use super::support::{World, assign, code, future, key, office, rows, world};

use console_attendance_application::calendar::{CrewInput, CrewMembersInput};
use console_attendance_application::schedule::{AssignInput, PatternInput, ScheduleDay};
use console_attendance_domain::schedule::{DayKind, Level};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, Duration, macros::date};
use uuid::Uuid;

fn work(start: u16) -> Value {
    json!({"kind": "WORK", "shift": {"start": start, "end": start + 540, "breaks": [{"start": start + 240, "end": start + 300}]}})
}

fn week(start: u16) -> Vec<Value> {
    let mut days = vec![work(start); 5];
    days.extend([
        json!({"kind": "REST_DAY"}),
        json!({"kind": "WEEKLY_HOLIDAY"}),
    ]);
    days
}

/// Two weeks: day shifts from 08:00, then night shifts from 20:00.
fn two_shift() -> PatternInput {
    let slots: Vec<Value> = week(480)
        .into_iter()
        .chain(week(1200))
        .enumerate()
        .map(|(i, day)| json!({"code": format!("{}", i + 1), "day": day}))
        .collect();
    PatternInput {
        kind: "ROTATION".into(),
        days: None,
        slots: Some(json!(slots)),
        ..office("Two shifts")
    }
}

fn staggered() -> PatternInput {
    PatternInput {
        kind: "STAGGERED".into(),
        start_choices: Some(vec![480, 540, 600]),
        ..office("Staggered")
    }
}

async fn made(w: &World, input: PatternInput) -> Uuid {
    let made = w.store.create_pattern(&w.hr(), &key(), input).await;
    made.unwrap().0.id
}

async fn crew(w: &World, name: &str, people: &[Uuid]) -> Uuid {
    let input = CrewInput {
        workplace_id: w.workplaces[0],
        name: name.into(),
    };
    let (crew, _) = w.store.create_crew(&w.hr(), &key(), input).await.unwrap();
    let members = CrewMembersInput {
        employee_ids: people.to_vec(),
        valid_from: date!(2026 - 01 - 01),
    };
    w.store
        .place_crew_members(&w.hr(), crew.id, &key(), members)
        .await
        .unwrap();
    crew.id
}

/// Gives the schedule and answers the id of its layer.
async fn give(w: &World, input: AssignInput) -> Uuid {
    let (receipt, _) = w
        .store
        .assign_schedule(&w.hr(), &key(), input)
        .await
        .unwrap();
    receipt.layers[0].id
}

async fn november(w: &World, person: Uuid) -> Vec<ScheduleDay> {
    w.store
        .schedule_calendar(&w.hr(), Level::Person, person, "2026-11".into())
        .await
        .unwrap()
        .days
}

fn on(days: &[ScheduleDay], date: Date) -> (Option<Level>, Option<u16>) {
    let day = days.iter().find(|d| d.date == date).unwrap();
    (day.decided_by, day.shift.as_ref().map(|s| s.start))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn each_kind_of_pattern_decides_from_the_nearest_level_it_is_given_at(owner: PgPool) {
    let w = world(owner).await;
    let [person, colleague, elsewhere] = w.people;
    let crew = crew(&w, "A", &[person]).await;
    let levels = [
        (Level::LegalEntity, w.entity),
        (Level::Workplace, w.workplaces[0]),
        (Level::Department, w.dept),
        (Level::Department, w.team),
        (Level::Crew, crew),
        (Level::Person, person),
    ];
    // Each kind has a week of November to itself: the pattern, its Monday, and what its Monday starts at.
    let kinds = [
        (made(&w, office("Weekly")).await, date!(2026 - 11 - 02), 540),
        (made(&w, two_shift()).await, date!(2026 - 11 - 09), 480),
        (made(&w, staggered()).await, date!(2026 - 11 - 16), 540),
    ];
    for (pattern, monday, start) in kinds {
        let sunday = monday + Duration::days(6);
        for (level, scope) in levels {
            let mut input = assign(level, scope, pattern, monday);
            input.effective_to = Some(monday + Duration::days(7));
            let preview = w
                .store
                .preview_schedule(&w.hr(), input.clone())
                .await
                .unwrap();
            assert!(preview.refusals.is_empty());
            let layer = give(&w, input).await;
            let days = november(&w, person).await;
            for day in days.iter().filter(|d| d.date >= monday && d.date <= sunday) {
                assert_eq!(day.layer_id, Some(layer), "{level:?} on {}", day.date);
                assert_eq!(day.decided_by, Some(level));
            }
            assert_eq!(on(&days, monday), (Some(level), Some(start)));
            assert_eq!(on(&days, sunday), (Some(level), None));
        }
        // Whoever has no nearer level keeps the farther one.
        let reached = [
            (colleague, Level::Department),
            (elsewhere, Level::LegalEntity),
        ];
        for (who, level) in reached {
            assert_eq!(
                on(&november(&w, who).await, monday),
                (Some(level), Some(start))
            );
        }
    }
    // Every schedule was bounded: nothing is decided once it ends.
    assert_eq!(
        on(&november(&w, person).await, date!(2026 - 11 - 23)),
        (None, None)
    );

    // A person takes one of the staggered starts; nobody else can be given one.
    let (pattern, monday, _) = kinds[2];
    let mut early = assign(Level::Person, person, pattern, monday);
    early.targets[0].start_choice = Some(480);
    give(&w, early.clone()).await;
    assert_eq!(on(&november(&w, person).await, monday).1, Some(480));
    early.targets[0].scope_kind = Level::Crew;
    early.targets[0].scope_id = crew;
    assert_eq!(
        code(w.store.assign_schedule(&w.hr(), &key(), early).await),
        "start_choice_invalid"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_crews_take_turns_in_one_two_shift_pattern(owner: PgPool) {
    let w = world(owner).await;
    let [first, second, _] = w.people;
    let crews = [
        crew(&w, "A", &[first]).await,
        crew(&w, "B", &[second]).await,
    ];
    let monday = date!(2026 - 11 - 09);
    let mut input = assign(Level::Crew, crews[0], made(&w, two_shift()).await, monday);
    // The second crew is a week further into the cycle, so it starts on nights.
    let mut other = input.targets[0].clone();
    other.scope_id = crews[1];
    other.rotation_start = Some(monday - Duration::days(7));
    input.targets.push(other);
    give(&w, input).await;
    let (one, two) = (november(&w, first).await, november(&w, second).await);
    for (date, starts) in [
        (monday, (480, 1200)),
        (monday + Duration::days(7), (1200, 480)),
        (monday + Duration::days(14), (480, 1200)),
    ] {
        assert_eq!(
            (on(&one, date).1, on(&two, date).1),
            (Some(starts.0), Some(starts.1)),
            "{date}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_changes_pattern_from_the_day_given_and_one_person_for_one_day(owner: PgPool) {
    let w = world(owner).await;
    let [person, colleague, _] = w.people;
    let (before, after) = (
        made(&w, office("Before")).await,
        made(
            &w,
            PatternInput {
                days: Some(json!(week(420))),
                ..office("After")
            },
        )
        .await,
    );
    let changed = date!(2026 - 11 - 16);
    give(
        &w,
        assign(Level::Department, w.dept, before, date!(2026 - 01 - 01)),
    )
    .await;
    give(&w, assign(Level::Department, w.dept, after, changed)).await;
    let one_day = date!(2026 - 11 - 18);
    let mut cover = assign(Level::Person, person, before, one_day);
    cover.reason = "SUBSTITUTE".into();
    cover.effective_to = Some(one_day + Duration::days(1));
    give(&w, cover).await;

    let days = november(&w, person).await;
    let department = |start| (Some(Level::Department), Some(start));
    for (date, expected) in [
        (date!(2026 - 11 - 13), department(540)),
        (changed, department(420)),
        (date!(2026 - 11 - 17), department(420)),
        (one_day, (Some(Level::Person), Some(540))),
        (date!(2026 - 11 - 19), department(420)),
    ] {
        assert_eq!(on(&days, date), expected, "{date}");
    }
    assert_eq!(
        on(&november(&w, colleague).await, one_day),
        department(420),
        "only that person's day changed"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_month_refuses_a_schedule_at_every_level(owner: PgPool) {
    let w = world(owner).await;
    let crew = crew(&w, "A", &[w.people[0]]).await;
    let pattern = made(&w, office("Weekly")).await;
    let month = future();
    sqlx::query("INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) VALUES ($1, $2, $3, '{}', $4)")
        .bind(w.org).bind(month).bind(w.branches[0]).bind(w.admin).execute(&w.owner).await.unwrap();
    for (level, scope) in [
        (Level::LegalEntity, w.entity),
        (Level::Workplace, w.workplaces[0]),
        (Level::Department, w.team),
        (Level::Crew, crew),
        (Level::Person, w.people[0]),
    ] {
        let input = assign(level, scope, pattern, month);
        let preview = w
            .store
            .preview_schedule(&w.hr(), input.clone())
            .await
            .unwrap();
        assert_eq!(preview.refusals[0].code, "schedule_month_closed");
        assert_eq!(
            code(w.store.assign_schedule(&w.hr(), &key(), input).await),
            "schedule_month_closed",
            "{level:?}"
        );
    }
    assert_eq!(rows(&w, "attendance_schedule_layers").await, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_schedule_cancelled_before_it_starts_leaves_the_days_as_they_were(owner: PgPool) {
    use console_attendance_application::schedule::ReasonInput;
    let w = world(owner).await;
    let (now, next) = (made(&w, office("Now")).await, made(&w, two_shift()).await);
    let first = future();
    let month = format!("{}-{:02}", first.year(), u8::from(first.month()));
    let read = async || {
        let days = w
            .store
            .schedule_calendar(&w.hr(), Level::Person, w.people[0], month.clone())
            .await
            .unwrap()
            .days;
        serde_json::to_value(days).unwrap()
    };
    give(
        &w,
        assign(
            Level::Workplace,
            w.workplaces[0],
            now,
            date!(2026 - 01 - 01),
        ),
    )
    .await;
    let as_they_were = read().await;
    let layer = give(&w, assign(Level::Department, w.team, next, first)).await;
    let changed = read().await;
    assert_ne!(changed, as_they_were);
    assert!(
        changed
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["decided_by"] == "DEPARTMENT" && d["kind"] != json!(DayKind::NoSchedule))
    );
    let reason = ReasonInput {
        reason: "wrong month".into(),
    };
    w.store.cancel_layer(&w.hr(), layer, reason).await.unwrap();
    assert_eq!(read().await, as_they_were);
}
