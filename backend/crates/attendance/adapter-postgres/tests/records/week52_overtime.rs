// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly hours list shows the overtime the board shows for the same days.
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, key, office, seed};
use console_attendance_adapter_postgres::{BoardQuery, BoardReadAccess};
use console_attendance_application::CloseMonth;
use console_attendance_domain::schedule::Level;
use serde_json::json;
use sqlx::PgPool;
use std::collections::BTreeMap;
use time::{Date, Duration, macros::date};
use uuid::Uuid;

/// Everyone's recognised and overtime minutes in the list for the week of `monday`, then the
/// overtime the board shows for the same seven days.
async fn shown(w: &World, monday: Date) -> BTreeMap<Uuid, (Option<i64>, Option<i64>, i64)> {
    let listed = w
        .store
        .week52_inputs(&w.hr(), monday, None, |_| {
            Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
        })
        .await
        .unwrap();
    let mut shown: BTreeMap<_, _> = listed
        .into_iter()
        .map(|r| (r.employee_id, (r.recognized_minutes, r.overtime_minutes, 0)))
        .collect();
    for offset in 0..7 {
        let query = BoardQuery {
            date: Some(monday + Duration::days(offset)),
            all_rows: true,
            ..Default::default()
        };
        let board = w.store.day_board(&w.hr(), query).await.unwrap();
        for row in board.groups.into_iter().flat_map(|g| g.rows) {
            let overtime = row.day.planned_vs_actual.map_or(0, |p| p.overtime_minutes);
            shown.get_mut(&row.employee_id).unwrap().2 += i64::from(overtime);
        }
    }
    shown
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn weekly_overtime_counts_the_week_as_the_board_does(owner: PgPool) {
    let w = scheduled(owner).await;
    super::recognition_rule::weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    let monday = date!(2026 - 10 - 12);
    // The first person's contract is for 30 hours and they work 35, all of them scheduled; the
    // second works 40, the last 8 on a day off.
    seed(
        &w.owner,
        format!(
            "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, \
               pay_unit, weekly_minutes, created_by) \
             VALUES ('{org}', '{part_time}', gen_random_uuid(), 'PART_TIME', '2026-01-01', 12000, 'HOURLY', 1800, '{admin}')",
            org = w.org, part_time = w.people[0], admin = w.admin,
        ),
    )
    .await;
    let on = |who, offset, value| cell(&w, who, monday + Duration::days(offset), value);
    let mut cells: Vec<_> = (0..5).map(|day| on(0, day, "9:00-17:00")).collect();
    cells.extend((0..4).map(|day| on(1, day, "=")));
    cells.push(on(1, 5, "9:00-17:00"));
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    let weekly = shown(&w, monday).await;
    assert_eq!(
        weekly[&w.people[0]],
        (Some(2100), Some(300), 300),
        "part time"
    );
    assert_eq!(weekly[&w.people[1]], (Some(2400), Some(0), 0), "full time");
}

/// Five days on, two off, by turns.
async fn five_on(w: &World) -> Uuid {
    let mut pattern = office("Five on, two off");
    let days = pattern.days.take().unwrap();
    let days = days.as_array().unwrap().iter().enumerate();
    pattern.kind = "ROTATION".into();
    pattern.slots = Some(
        days.map(|(i, d)| json!({"code": format!("D{i}"), "day": d}))
            .collect(),
    );
    let created = w.store.create_pattern(&w.hr(), &key(), pattern).await;
    created.unwrap().0.id
}

/// Gives a person `pattern` from a day on, for so many days or for good; a rotation starts that day.
async fn give(w: &World, who: usize, pattern: Uuid, from: Date, days: Option<i64>, reason: &str) {
    let mut given = assign(Level::Person, w.people[who], pattern, from);
    given.effective_to = days.map(|n| from + Duration::days(n));
    given.reason = reason.into();
    let done = w.store.assign_schedule(&w.hr(), &key(), given).await;
    done.unwrap();
}

/// Records the days of October as the schedule in force has them.
async fn worked(w: &World, who: usize, days: impl IntoIterator<Item = u8>) {
    let cells = days
        .into_iter()
        .map(|d| cell(w, who, date!(2026 - 10 - 01).replace_day(d).unwrap(), "="))
        .collect();
    let saved = w.store.save_entries(&w.hr(), &key(), save(cells)).await;
    saved.unwrap();
}

/// The first person works five days on, two off, from Wednesday the 14th, and has worked the five.
/// Also the rotation, and the office hours of Monday to Friday.
async fn five_on_from_wednesday(owner: PgPool) -> (World, Uuid, Uuid) {
    let w = scheduled(owner).await;
    super::recognition_rule::weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    let turns = five_on(&w).await;
    give(&w, 0, turns, date!(2026 - 10 - 14), None, "STANDARD").await;
    worked(&w, 0, 14..19).await;
    let hours = office("Office");
    let hours = w.store.create_pattern(&w.hr(), &key(), hours).await;
    let hours = hours.unwrap().0.id;
    (w, turns, hours)
}

/// Covering for someone on a rest day is the sixth day of the same week, whatever pattern the day
/// was covered with.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_covered_for_someone_else_stays_in_the_persons_own_week(owner: PgPool) {
    let (w, _, hours) = five_on_from_wednesday(owner).await;
    let covered = date!(2026 - 10 - 20);
    give(&w, 0, hours, covered, Some(1), "SUBSTITUTE").await;
    worked(&w, 0, [20]).await;
    assert_eq!(
        shown(&w, date!(2026 - 10 - 19)).await[&w.people[0]],
        (Some(480), Some(480), 480)
    );
}

/// A Monday to Friday week with a rotation's shift covered on the Saturday: the list, the board
/// and the closed month, which pay takes, hold the same overtime.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_saturday_covered_for_a_rotation_is_overtime_in_the_closed_month_too(owner: PgPool) {
    let w = scheduled(owner).await;
    super::recognition_rule::weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    let turns = five_on(&w).await;
    let saturday = date!(2026 - 10 - 24);
    give(&w, 1, turns, saturday, Some(1), "SUBSTITUTE").await;
    super::close_snapshot::record_month(&w, "2026-10", vec![]).await;
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    w.store.close_month(&w.hr(), close).await.unwrap();
    assert_eq!(
        shown(&w, date!(2026 - 10 - 19)).await[&w.people[1]],
        (Some(2880), Some(480), 480)
    );
    let frozen: Vec<(Date, i32)> = sqlx::query_as(
        "SELECT work_date, overtime FROM attendance_close_snapshot_days \
         WHERE employee_id = $1 AND overtime > 0",
    )
    .bind(w.people[1])
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(frozen, [(saturday, 480)]);
}

/// Other hours for a while run through the person's own weeks. Somebody without a schedule of
/// their own counts from Monday, as on the days before and after them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn other_hours_for_a_while_start_no_week_of_their_own(owner: PgPool) {
    let (w, turns, hours) = five_on_from_wednesday(owner).await;
    let monday = date!(2026 - 10 - 19);
    // The sixth and the seventh day of the week from the 14th, then three days of the next.
    give(&w, 0, hours, monday, Some(7), "TEMPORARY").await;
    worked(&w, 0, 19..24).await;
    // Off on the 19th and 20th by turns, and the 19th covered for somebody.
    let wednesday = date!(2026 - 10 - 14);
    give(&w, 2, turns, wednesday, Some(14), "TEMPORARY").await;
    give(&w, 2, hours, monday, Some(1), "SUBSTITUTE").await;
    worked(&w, 2, std::iter::once(19).chain(21..26)).await;
    let week = shown(&w, monday).await;
    assert_eq!(week[&w.people[0]], (Some(2400), Some(960), 960));
    assert_eq!(week[&w.people[2]], (Some(2880), Some(480), 480));
}

/// A rotation counts its week from the day it started on, so the list's Monday can be the sixth
/// day of the week. The five days before it count wherever the person was placed on them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_week_begun_in_a_former_workplace_still_fills_the_limit(owner: PgPool) {
    let (w, ..) = five_on_from_wednesday(owner).await;
    let monday = date!(2026 - 10 - 19);
    let sixth = save(vec![cell(&w, 0, monday, "9:00-17:00")]);
    w.store.save_entries(&w.hr(), &key(), sixth).await.unwrap();
    assert_eq!(
        shown(&w, monday).await[&w.people[0]],
        (Some(480), Some(480), 480)
    );
    seed(
        &w.owner,
        format!(
            "UPDATE employment_assignments SET valid_to = '{monday}' WHERE employee_id = '{who}'; \
             INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
             VALUES ('{org}', '{who}', '{entity}', '{seoul}', '{monday}', 'TRANSFER', '{admin}', gen_random_uuid())",
            who = w.people[0], org = w.org, entity = w.entity, seoul = w.workplaces[1], admin = w.admin,
        ),
    )
    .await;
    assert_eq!(
        shown(&w, monday).await[&w.people[0]],
        (Some(480), Some(480), 480)
    );
}
