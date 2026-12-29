// SPDX-License-Identifier: LicenseRef-Proprietary
//! A day clocked as scheduled after a close waits where the plan itself holds overtime: a week past
//! 40 hours, or past the hours of a part-time contract.
use console_attendance_adapter_postgres::{GridQuery, waits_for_hr};
use console_attendance_application::CallerScope;
use console_attendance_application::records_read::MonthGrid;
use console_attendance_domain::schedule::Level;
use serde_json::json;
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration};
use uuid::Uuid;

use super::after_close::{at, org_tx};
use super::after_close_pay::{as_scheduled, paid_monthly, wage};
use super::own_month::linked;
use super::own_uncounted::{clocks, clocks_stored};
use super::save::{cell, save};
use super::support::{TestReads, World, assign, key, office, seed};

const MONDAY: Date = date!(2026 - 09 - 14);
const DAY: [(&str, i64); 2] = [("CLOCK_IN", 540), ("CLOCK_OUT", 1080)];

/// Six days of eight hours and three off from a Monday on, for a person or a workplace.
async fn six_on_three_off(w: &World, level: Level, scope: Uuid, from: Date) {
    let mut pattern = office(&key());
    let office = pattern.days.take().unwrap();
    let (work, off) = (&office[0], &office[6]);
    let slots =
        (0..9).map(|n| json!({"code": n.to_string(), "day": if n < 6 { work } else { off }}));
    pattern.kind = "ROTATION".into();
    pattern.slots = Some(slots.collect());
    let hr = w.hr();
    let (pattern, _) = w.store.create_pattern(&hr, &key(), pattern).await.unwrap();
    let mut assigned = assign(level, scope, pattern.id, from);
    assigned.targets[0].rotation_start = Some(from);
    let assigned = w.store.assign_schedule(&hr, &key(), assigned).await;
    assigned.unwrap();
}

/// A part-time contract of the first person's, in place of the one before it.
async fn part_time(w: &World, from: Date, daily: u32, weekly: u32) {
    let sql = format!(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, pay_unit, daily_minutes, weekly_minutes, supersedes_id, created_by) \
         SELECT '{}', '{}', gen_random_uuid(), 'PART_TIME', '{from}', 2000000, 'MONTHLY', {daily}, {weekly}, \
           (SELECT c.id FROM employee_contracts c WHERE NOT EXISTS (SELECT 1 FROM employee_contracts s WHERE s.supersedes_id = c.id)), '{}'",
        w.org, w.people[0], w.admin
    );
    seed(&w.owner, sql).await;
}

/// The month of a day as this reader sees it.
async fn grid(w: &World, reader: &CallerScope, day: Date) -> MonthGrid {
    let query = GridQuery {
        month: day.to_string()[..7].into(),
        limit: 100,
        ..Default::default()
    };
    w.store.month_grid(reader, query).await.unwrap()
}

/// Whether one person's day waits for a decision in it.
fn asked(grid: &MonthGrid, w: &World, who: usize, day: Date) -> bool {
    let mut rows = grid.rows.iter();
    let row = rows.find(|row| row.employee_id == w.people[who]).unwrap();
    let cell = row.cells.iter().find(|cell| cell.date == day);
    cell.unwrap().clock_difference.unwrap().owed
}

/// The same for all of HR. The person hears the same when they clock out.
async fn owed(w: &World, who: usize, day: Date) -> bool {
    let owed = asked(&grid(w, &w.hr(), day).await, w, who, day);
    let mut tx = org_tx(w).await;
    let pressed = at(day, 1080) + Duration::seconds(30);
    let receipt = waits_for_hr(&mut tx, w.org, w.people[who], pressed).await;
    assert_eq!(receipt.unwrap(), owed, "the receipt of {who} on {day}");
    owed
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_as_scheduled_past_a_limit_is_owed_to_monthly_pay_too(owner: PgPool) {
    let (w, _) = linked(owner).await;
    paid_monthly(&w).await;
    six_on_three_off(&w, Level::Person, w.people[1], MONDAY).await;
    // The first person also worked the Saturday before, and it is on record.
    let saturday = cell(&w, 0, MONDAY - Duration::days(2), "9-18");
    let (hr, key) = (w.hr(), key());
    let saved = w.store.save_entries(&hr, &key, save(vec![saturday]));
    saved.await.unwrap();
    as_scheduled(&w, 1).await;
    let week_before = MONDAY - Duration::days(7);
    clocks_stored(&w, 0, week_before, &DAY, 8 * 1440).await;
    clocks(&w, 1, MONDAY, &DAY).await;

    assert!(owed(&w, 0, week_before).await, "40 hours and a Saturday");
    assert!(owed(&w, 1, MONDAY).await, "six days of eight hours");
    assert!(!owed(&w, 0, MONDAY).await, "40 hours in five days");
    // Each contract replaces the one before it.
    for (daily, weekly, asked) in [(480, 1800, true), (360, 2400, true), (480, 2400, false)] {
        part_time(&w, date!(2026 - 09 - 01), daily, weekly).await;
        let hours = format!("a contract for {daily} minutes a day and {weekly} a week");
        assert_eq!(owed(&w, 0, MONDAY).await, asked, "{hours}");
    }
}

/// The first or last day of a person's employment.
async fn employed(w: &World, who: usize, column: &str, day: Date) {
    let sql = format!(
        "UPDATE employees SET {column}='{day}' WHERE id='{}'",
        w.people[who]
    );
    seed(&w.owner, sql).await;
}

/// Pay reads the limits of a week on the first day of it on which the person is placed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_week_begun_or_ended_by_the_job_counts_only_its_days(owner: PgPool) {
    let (w, _) = linked(owner).await;
    paid_monthly(&w).await;
    for who in [1, 2] {
        six_on_three_off(&w, Level::Person, w.people[who], MONDAY).await;
    }
    as_scheduled(&w, 0).await;
    let [wednesday, thursday] = [2, 3].map(|n| MONDAY + Duration::days(n));
    for (who, day) in [(0, wednesday), (1, thursday), (2, MONDAY)] {
        clocks(&w, who, day, &DAY).await;
    }
    part_time(&w, wednesday, 360, 2400).await;
    let whole = [
        owed(&w, 0, wednesday).await,
        owed(&w, 1, thursday).await,
        owed(&w, 2, MONDAY).await,
    ];
    let cases = "a week begun full-time, two of six days";
    assert_eq!(whole, [false, true, true], "{cases}");
    employed(&w, 0, "hire_on", wednesday).await;
    employed(&w, 1, "hire_on", thursday).await;
    employed(&w, 2, "exit_on", wednesday).await;
    let part = [
        owed(&w, 0, wednesday).await,
        owed(&w, 1, thursday).await,
        owed(&w, 2, MONDAY).await,
    ];
    let cases = "hired for six hours a day, hired for three days, left after three";
    assert_eq!(part, [true, false, false], "{cases}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_holiday_in_the_week_is_no_planned_work(owner: PgPool) {
    let (w, _) = linked(owner).await;
    let from = date!(2025 - 01 - 01);
    let wages = [0, 1].map(|who| wage(&w, who, "MONTHLY", from));
    seed(&w.owner, wages.concat()).await;
    // Thursday to Saturday are the holidays of the harvest festival.
    let festival = MONDAY + Duration::days(7);
    six_on_three_off(&w, Level::Person, w.people[0], festival).await;
    let new_year = date!(2025 - 12 - 29);
    six_on_three_off(&w, Level::Person, w.people[1], new_year).await;
    as_scheduled(&w, 0).await;
    let lock = format!(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by, locked_at) \
         VALUES ('{}', 'payroll', '2025-12-01', '2025-12-31', 'payroll', '{}', '2025-12-28 00:00+09')",
        w.org, w.admin
    );
    seed(&w.owner, lock).await;
    clocks(&w, 0, festival, &DAY).await;
    clocks(&w, 1, new_year, &DAY).await;
    let planned = [owed(&w, 0, festival).await, owed(&w, 1, new_year).await];
    let cases = "three of six days are holidays, 40 hours beside New Year's Day";
    assert_eq!(planned, [false, false], "{cases}");
}

/// Moves a person to the other workplace.
async fn moved(w: &World, who: usize, to: usize, on: Date) {
    let (org, person) = (w.org, w.people[who]);
    let sql = format!(
        "UPDATE employment_assignments SET valid_to='{on}' WHERE employee_id='{person}'; \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         VALUES ('{org}', '{person}', '{}', '{}', '{on}', 'HIRE', '{}', gen_random_uuid())",
        w.entity, w.workplaces[to], w.admin
    );
    seed(&w.owner, sql).await;
}

/// The days before a move count in the week, seen or not. Seoul has no schedule of its own.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reader_of_one_workplace_is_asked_about_the_same_days(owner: PgPool) {
    let (w, _) = linked(owner).await;
    paid_monthly(&w).await;
    six_on_three_off(&w, Level::Workplace, w.workplaces[0], MONDAY).await;
    six_on_three_off(&w, Level::Person, w.people[1], MONDAY).await;
    as_scheduled(&w, 0).await;
    let [wednesday, thursday] = [2, 3].map(|n| MONDAY + Duration::days(n));
    for (who, to) in [(1, 1), (2, 0)] {
        moved(&w, who, to, thursday).await;
        clocks(&w, who, wednesday, &DAY).await;
        clocks(&w, who, thursday, &DAY).await;
    }
    let pyeongtaek = CallerScope {
        branch_ids: vec![w.branches[0]],
        org_wide: false,
        ..w.hr()
    };
    // Six planned days over both workplaces, and three since the move.
    for (who, reader, six) in [(1, w.seoul_hr(), true), (2, pyeongtaek, false)] {
        assert_eq!(owed(&w, who, thursday).await, six, "all of HR, {who}");
        assert!(owed(&w, who, wednesday).await, "the day before, {who}");
        let seen = grid(&w, &reader, thursday).await;
        assert_eq!(asked(&seen, &w, who, thursday), six, "one workplace, {who}");
        let summary = seen.summary.unwrap();
        assert_eq!(
            summary.clock_difference_days + summary.clock_difference_as_scheduled_days,
            2,
            "one day of each person who moved: the one worked at this workplace"
        );
    }
}
