// SPDX-License-Identifier: LicenseRef-Proprietary
//! A day clocked as scheduled after a close waits where the plan itself holds overtime: a week past
//! 40 hours, or past the hours of a part-time contract.
use console_attendance_adapter_postgres::waits_for_hr;
use console_attendance_domain::schedule::Level;
use serde_json::json;
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration};

use super::after_close::{at, board, org_tx};
use super::after_close_pay::{as_scheduled, paid_monthly};
use super::own_month::linked;
use super::own_uncounted::{clocks, clocks_stored};
use super::save::{cell, save};
use super::support::{World, assign, key, office, seed};

const MONDAY: Date = date!(2026 - 09 - 14);

/// Six days of eight hours and three off for one person, from the Monday on.
async fn six_on_three_off(w: &World, who: usize) {
    let mut pattern = office("Six on, three off");
    let office = pattern.days.take().unwrap();
    let (work, off) = (&office[0], &office[6]);
    let slots =
        (0..9).map(|n| json!({"code": n.to_string(), "day": if n < 6 { work } else { off }}));
    pattern.kind = "ROTATION".into();
    pattern.slots = Some(slots.collect());
    let hr = w.hr();
    let (pattern, _) = w.store.create_pattern(&hr, &key(), pattern).await.unwrap();
    let mut assigned = assign(Level::Person, w.people[who], pattern.id, MONDAY);
    assigned.targets[0].rotation_start = Some(MONDAY);
    let assigned = w.store.assign_schedule(&hr, &key(), assigned).await;
    assigned.unwrap();
}

/// A part-time contract of the first person's, in place of the one before it.
async fn part_time(w: &World, daily: u32, weekly: u32) {
    let sql = format!(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, pay_unit, daily_minutes, weekly_minutes, supersedes_id, created_by) \
         SELECT '{}', '{}', gen_random_uuid(), 'PART_TIME', '2026-09-01', 2000000, 'MONTHLY', {daily}, {weekly}, \
           (SELECT c.id FROM employee_contracts c WHERE NOT EXISTS (SELECT 1 FROM employee_contracts s WHERE s.supersedes_id = c.id)), '{}'",
        w.org, w.people[0], w.admin
    );
    seed(&w.owner, sql).await;
}

/// Whether HR is asked about what one person clocked on a day.
async fn owed(w: &World, who: usize, day: Date) -> bool {
    let (_, marked) = board(w).await;
    let found = marked
        .iter()
        .find(|(person, on, _)| (*person, *on) == (w.people[who], day));
    found.unwrap().2.owed
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_as_scheduled_past_a_limit_is_owed_to_monthly_pay_too(owner: PgPool) {
    let (w, _) = linked(owner).await;
    paid_monthly(&w).await;
    six_on_three_off(&w, 1).await;
    // The first person also worked the Saturday before, and it is on record.
    let saturday = cell(&w, 0, MONDAY - Duration::days(2), "9-18");
    let (hr, key) = (w.hr(), key());
    let saved = w.store.save_entries(&hr, &key, save(vec![saturday]));
    saved.await.unwrap();
    as_scheduled(&w, 1).await;
    let (week_before, until) = (MONDAY - Duration::days(7), 1080);
    let day = [("CLOCK_IN", 540), ("CLOCK_OUT", until)];
    clocks_stored(&w, 0, week_before, &day, 8 * 1440).await;
    clocks(&w, 1, MONDAY, &day).await;

    assert!(owed(&w, 0, week_before).await, "40 hours and a Saturday");
    assert!(owed(&w, 1, MONDAY).await, "six days of eight hours");
    assert!(!owed(&w, 0, MONDAY).await, "40 hours in five days");
    // Each contract replaces the one before it.
    for (daily, weekly, asked) in [(480, 1800, true), (360, 2400, true), (480, 2400, false)] {
        part_time(&w, daily, weekly).await;
        let hours = format!("a contract for {daily} minutes a day and {weekly} a week");
        assert_eq!(owed(&w, 0, MONDAY).await, asked, "HR's mark: {hours}");
        let mut tx = org_tx(&w).await;
        let pressed = at(MONDAY, until) + Duration::seconds(30);
        let receipt = waits_for_hr(&mut tx, w.org, w.people[0], pressed).await;
        assert_eq!(receipt.unwrap(), asked, "the receipt: {hours}");
    }
}
