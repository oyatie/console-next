// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly hours list shows the overtime the board shows for the same days.
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, key, office, seed};
use console_attendance_adapter_postgres::{BoardQuery, BoardReadAccess};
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

/// The first person works five days on, two off, from a Wednesday, and has worked the five.
async fn five_on_from_wednesday(owner: PgPool) -> World {
    let w = scheduled(owner).await;
    super::recognition_rule::weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    let wednesday = date!(2026 - 10 - 14);
    let mut pattern = office("Five on, two off");
    let days = pattern.days.take().unwrap();
    let days = days.as_array().unwrap().iter().enumerate();
    pattern.kind = "ROTATION".into();
    pattern.slots = Some(
        days.map(|(i, d)| json!({"code": format!("D{i}"), "day": d}))
            .collect(),
    );
    let (pattern, _) = w
        .store
        .create_pattern(&w.hr(), &key(), pattern)
        .await
        .unwrap();
    let mut assignment = assign(Level::Person, w.people[0], pattern.id, wednesday);
    assignment.targets[0].rotation_start = Some(wednesday);
    w.store
        .assign_schedule(&w.hr(), &key(), assignment)
        .await
        .unwrap();
    let cells = (0..5)
        .map(|day| cell(&w, 0, wednesday + Duration::days(day), "="))
        .collect();
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    w
}

/// Covering for someone on a rest day is the sixth day of the same week, whatever pattern the day
/// was covered with.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_covered_for_someone_else_stays_in_the_persons_own_week(owner: PgPool) {
    let w = five_on_from_wednesday(owner).await;
    let (monday, covered) = (date!(2026 - 10 - 19), date!(2026 - 10 - 20));
    let (pattern, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("Covered"))
        .await
        .unwrap();
    let mut cover = assign(Level::Person, w.people[0], pattern.id, covered);
    cover.effective_to = Some(covered + Duration::days(1));
    cover.reason = "SUBSTITUTE".into();
    w.store
        .assign_schedule(&w.hr(), &key(), cover)
        .await
        .unwrap();
    let worked = save(vec![cell(&w, 0, covered, "=")]);
    w.store.save_entries(&w.hr(), &key(), worked).await.unwrap();
    assert_eq!(
        shown(&w, monday).await[&w.people[0]],
        (Some(480), Some(480), 480)
    );
}

/// A rotation counts its week from the day it started on, so the list's Monday can be the sixth
/// day of the week. The five days before it count wherever the person was placed on them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_week_begun_in_a_former_workplace_still_fills_the_limit(owner: PgPool) {
    let w = five_on_from_wednesday(owner).await;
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
