// SPDX-License-Identifier: LicenseRef-Proprietary
//! The days of a month follow the department history as it reads now: a move recorded late, a move
//! and back, a while in no department, a move rescinded, a change made without a date. A later
//! move leaves a closed month alone.
use std::collections::BTreeMap;

use console_attendance_adapter_postgres::{BoardQuery, GridQuery};
use console_attendance_application::CloseMonth;
use console_attendance_application::schedule::PatternInput;
use console_attendance_domain::schedule::{DayKind, Level};
use serde_json::json;
use sqlx::PgPool;
use time::{Date, macros::date};
use uuid::Uuid;

use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, key, seed};

/// One Tuesday in each week of October.
const TUESDAYS: [Date; 4] = [
    date!(2026 - 10 - 06),
    date!(2026 - 10 - 13),
    date!(2026 - 10 - 20),
    date!(2026 - 10 - 27),
];
/// Planned minutes at the workplace, and in the department that works afternoons only.
const SITE: u32 = 480;
const AFTERNOONS: u32 = 300;

/// The first person works at the site in no department with a schedule of its own.
async fn hired(owner: PgPool) -> World {
    let w = with_afternoons(owner).await;
    moved(&w, None, Some(w.dept), date!(2020 - 01 - 02)).await;
    w
}

/// The site, and a department that works afternoons only.
async fn with_afternoons(owner: PgPool) -> World {
    let w = scheduled(owner).await;
    let work = json!({"kind": "WORK", "shift": {"start": 780, "end": 1110, "breaks": [{"start": 900, "end": 930}]}});
    let afternoons = PatternInput {
        name: "Afternoons".into(),
        kind: "WEEKLY".into(),
        holiday_rule: None,
        days: Some(
            json!([work, work, work, work, work, {"kind": "REST_DAY"}, {"kind": "WEEKLY_HOLIDAY"}]),
        ),
        slots: None,
        start_choices: None,
    };
    let (pattern, _) = w
        .store
        .create_pattern(&w.hr(), &key(), afternoons)
        .await
        .unwrap();
    let from = date!(2026 - 01 - 01);
    let input = assign(Level::Department, w.team, pattern.id, from);
    w.store
        .assign_schedule(&w.hr(), &key(), input)
        .await
        .unwrap();
    w
}

/// Changes the employee's own record alone, as setup, an import and a correction do.
async fn placed(w: &World, unit: Uuid) {
    seed(
        &w.owner,
        format!(
            "UPDATE employees SET org_unit_id = '{unit}' WHERE id = '{}'",
            w.people[0]
        ),
    )
    .await;
}

/// Records a move as HR does: the dated event, and the employee's own record.
async fn moved(w: &World, from: Option<Uuid>, to: Option<Uuid>, on: Date) -> Uuid {
    let id = Uuid::new_v4();
    // Leaving every department is recorded by the label alone.
    let label = |unit: Option<Uuid>| unit.map(|u| u.to_string());
    sqlx::query(
        "WITH head AS (UPDATE employees SET org_unit_id = $4 WHERE id = $2) \
         INSERT INTO employee_lifecycle_events (id, org_id, employee_id, event_type, to_status, \
           from_org_unit_id, to_org_unit_id, from_org_unit, to_org_unit, effective_date, comment, created_by) \
         VALUES ($8, $1, $2, 'TRANSFER', 'ACTIVE', $3, $4, $5, $6, $7::text, 'move', $9)",
    )
    .bind(w.org)
    .bind(w.people[0])
    .bind(from)
    .bind(to)
    .bind(label(from))
    .bind(label(to))
    .bind(on.to_string())
    .bind(id)
    .bind(w.admin)
    .execute(&w.owner)
    .await
    .unwrap();
    id
}

/// What the board of `date` calls the group the first person is in.
async fn board_group(w: &World, date: Date) -> String {
    let query = BoardQuery {
        date: Some(date),
        all_rows: true,
        ..Default::default()
    };
    let board = w.store.day_board(&w.hr(), query).await.unwrap();
    let mut groups = board.groups.into_iter();
    let mine = groups.find(|g| g.rows.iter().any(|r| r.employee_id == w.people[0]));
    mine.unwrap().name
}

async fn planned(w: &World) -> [u32; 4] {
    let person = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    let days: BTreeMap<Date, u32> = person
        .days
        .iter()
        .map(|d| {
            (
                d.date,
                d.planned_vs_actual.as_ref().unwrap().scheduled_minutes,
            )
        })
        .collect();
    TUESDAYS.map(|day| days[&day])
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_follow_the_department_history_as_it_reads_now(owner: PgPool) {
    let w = hired(owner).await;
    let (old, new) = (Some(w.dept), Some(w.team));
    assert_eq!(planned(&w).await, [SITE; 4]);

    moved(&w, old, new, date!(2026 - 10 - 08)).await;
    let recorded_late = [SITE, AFTERNOONS, AFTERNOONS, AFTERNOONS];
    assert_eq!(planned(&w).await, recorded_late, "a move recorded late");

    moved(&w, new, None, date!(2026 - 10 - 15)).await;
    moved(&w, None, new, date!(2026 - 10 - 22)).await;
    let a_while_in_none = [SITE, AFTERNOONS, SITE, AFTERNOONS];
    assert_eq!(planned(&w).await, a_while_in_none, "a while in none");

    let last = moved(&w, new, old, date!(2026 - 10 - 26)).await;
    let back = [SITE, AFTERNOONS, SITE, SITE];
    assert_eq!(planned(&w).await, back, "back where they came from");

    // HR may rescind the latest change alone, which gives the record back what it held before.
    seed(&w.owner, format!(
        "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, to_status, effective_date, comment, created_by, voids_event_id) \
         VALUES ('{org}', '{who}', 'RESCIND', 'ACTIVE', '2026-10-26', 'not moved', '{admin}', '{last}')",
        org = w.org, who = w.people[0], admin = w.admin,
    )).await;
    placed(&w, w.team).await;
    assert_eq!(
        planned(&w).await,
        a_while_in_none,
        "the last move rescinded"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_before_a_move_keep_the_department_it_left(owner: PgPool) {
    let w = with_afternoons(owner).await;
    // Placed at setup, so nothing dated says where they were before their first move.
    placed(&w, w.dept).await;
    moved(&w, Some(w.dept), Some(w.team), date!(2026 - 10 - 08)).await;
    let from_the_move = [SITE, AFTERNOONS, AFTERNOONS, AFTERNOONS];
    assert_eq!(planned(&w).await, from_the_move, "a first move");

    // The schedule reads tell the same days, and the order of levels of the month's first day.
    let read = w
        .store
        .schedule_calendar(&w.hr(), Level::Person, w.people[0], "2026-10".into())
        .await
        .unwrap();
    let minutes = TUESDAYS.map(|day| {
        let day = read.days.iter().find(|d| d.date == day).unwrap();
        u32::from(day.shift.as_ref().unwrap().minutes)
    });
    assert_eq!(minutes, from_the_move);
    let level = |level| read.stack.iter().find(|e| e.level == level).unwrap();
    assert_eq!(level(Level::Department).scope_id, Some(w.dept));
    assert!(level(Level::Workplace).wins, "{:?}", read.stack);

    // A change without a date after the move is what the next move says it left.
    placed(&w, w.dept).await;
    moved(&w, Some(w.dept), Some(w.team), date!(2026 - 10 - 26)).await;
    let changed_since = [SITE, SITE, SITE, AFTERNOONS];
    assert_eq!(planned(&w).await, changed_since, "changed without a date");

    // The board names the department they left even once that is dissolved.
    let named = board_group(&w, TUESDAYS[0]).await;
    assert_ne!(named, board_group(&w, TUESDAYS[3]).await);
    let dissolve = |unit: String| {
        let sql = format!(
            "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
             SELECT org_id, org_unit_id, version + 1, gen_random_uuid(), actor_id, payload_digest, attributes || '{{\"status\": \"dissolved\"}}', receipt \
             FROM org_unit_revisions WHERE org_unit_id = {unit} ORDER BY version DESC LIMIT 1"
        );
        seed(&w.owner, sql)
    };
    dissolve(format!("'{}'", w.dept)).await;
    assert_eq!(board_group(&w, TUESDAYS[0]).await, named);
    // Its line on that day still opens, also once its workplace is closed.
    let line = async || {
        let line = BoardQuery {
            date: Some(TUESDAYS[0]),
            unit_id: Some(w.dept),
            all_rows: true,
            ..Default::default()
        };
        let opened = w.store.day_board(&w.hr(), line).await.unwrap();
        let mut rows = opened.groups.iter().flat_map(|g| &g.rows);
        rows.any(|r| r.employee_id == w.people[0])
    };
    assert!(line().await);
    let site = format!(
        "(SELECT org_unit_id FROM org_unit_placements WHERE represents_workplace AND workplace_id = '{}')",
        w.workplaces[0]
    );
    dissolve(site.clone()).await;
    let closed = format!(
        "UPDATE org_unit_placements SET valid_to = '2026-12-31' WHERE represents_workplace AND org_unit_id = {site}"
    );
    seed(&w.owner, closed).await;
    assert!(line().await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_move_leaves_a_closed_month_as_it_was(owner: PgPool) {
    let w = hired(owner).await;
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let mut cells = Vec::new();
    for who in [0, 1] {
        let row = grid.rows.iter().find(|r| r.employee_id == w.people[who]);
        let days = row.unwrap().cells.iter();
        let worked = days.filter(|day| day.plan_kind == DayKind::Work);
        cells.extend(worked.map(|day| cell(&w, who, day.date, "=")));
    }
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    w.store.close_month(&w.hr(), close).await.unwrap();
    moved(&w, Some(w.dept), Some(w.team), date!(2026 - 11 - 02)).await;

    assert_eq!(planned(&w).await, [SITE; 4]);
    let frozen: Vec<i32> = sqlx::query_scalar(
        "SELECT scheduled_minutes FROM attendance_close_snapshot_days \
         WHERE employee_id = $1 AND work_date = ANY($2) ORDER BY work_date",
    )
    .bind(w.people[0])
    .bind(TUESDAYS)
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(frozen, [480; 4]);
}
