// SPDX-License-Identifier: LicenseRef-Proprietary
//! A move between departments with different schedules in the middle of a month: the board, the
//! grid, the person's month, saved overtime and the close, which pay reads, judge every day of
//! the month by the department the person was in that day, which also decides who may read it.
use std::collections::BTreeMap;

use console_attendance_adapter_postgres::{BoardQuery, GridQuery};
use console_attendance_application::CloseMonth;
use console_attendance_application::overtime::{OvertimeAction, OvertimeDecisionInput};
use console_attendance_application::records_read::DayRead;
use console_attendance_application::schedule::PatternInput;
use console_attendance_domain::records::IntervalCategory;
use console_attendance_domain::schedule::{DayKind, Level};
use serde_json::json;
use sqlx::PgPool;
use time::{Date, Duration, macros::date};
use uuid::Uuid;

use super::department::department;
use super::overtime::allow;
use super::recognition_rule::weekly_limit_from;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, key, seed};

const FIRST: Date = date!(2026 - 10 - 01);
const BEFORE_MOVE: Date = date!(2026 - 10 - 06);
const MOVED_ON: Date = date!(2026 - 10 - 14);
const SATURDAY: Date = date!(2026 - 10 - 17);
const AFTER_MOVE: Date = date!(2026 - 10 - 20);

/// Planned and overtime minutes of a day.
type Judged = BTreeMap<Date, (u32, u32)>;

fn october() -> impl Iterator<Item = Date> {
    (0..31).map(|n| FIRST + Duration::days(n))
}

fn judged(day: &DayRead) -> (u32, u32) {
    let p = day.planned_vs_actual.as_ref().unwrap();
    (p.scheduled_minutes, p.overtime_minutes)
}

fn month() -> GridQuery {
    GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    }
}

/// The first person moved from the site-schedule department to one that works 13:00-18:30; the
/// second stayed. Both worked every planned day, two long days and a Saturday.
async fn moved(owner: PgPool) -> World {
    let w = scheduled(owner).await;
    weekly_limit_from(&w, FIRST).await;
    let [mover, stayer, approver] = w.people;
    let (old, new) = (w.dept, w.team);
    seed(&w.owner, format!(
        "UPDATE employees SET org_unit_id='{old}' WHERE id='{stayer}'; \
         UPDATE users SET employee_id='{approver}' WHERE id='{admin}'; \
         INSERT INTO employee_lifecycle_events \
           (org_id, employee_id, event_type, to_status, from_org_unit_id, to_org_unit_id, effective_date, comment, created_by) \
         VALUES ('{org}', '{mover}', 'ONBOARD', 'ACTIVE', NULL, '{old}', '2020-01-02', 'hire', '{admin}'), \
                ('{org}', '{stayer}', 'ONBOARD', 'ACTIVE', NULL, '{old}', '2020-01-02', 'hire', '{admin}'), \
                ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{old}', '{new}', '{MOVED_ON}', 'move', '{admin}')",
        org = w.org, admin = w.admin,
    )).await;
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
    w.store
        .assign_schedule(
            &w.hr(),
            &key(),
            assign(Level::Department, new, pattern.id, from),
        )
        .await
        .unwrap();
    let grid = w.store.month_grid(&w.hr(), month()).await.unwrap();
    let mut cells = Vec::new();
    for who in [0, 1] {
        let row = grid.rows.iter().find(|r| r.employee_id == w.people[who]);
        for day in &row.unwrap().cells {
            match day.date {
                BEFORE_MOVE | AFTER_MOVE => cells.push(cell(&w, who, day.date, "9-20")),
                SATURDAY => cells.push(cell(&w, who, day.date, "9-17")),
                _ if day.plan_kind == DayKind::Work => cells.push(cell(&w, who, day.date, "=")),
                _ => {}
            }
        }
    }
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    w
}

/// Every day of October the board shows `who` on, to a reader of everyone or of `units` only.
async fn boards(w: &World, who: Uuid, units: Option<Vec<Uuid>>) -> BTreeMap<Date, DayRead> {
    let mut days = BTreeMap::new();
    for date in october() {
        let query = BoardQuery {
            date: Some(date),
            all_rows: true,
            ..Default::default()
        };
        let board = match &units {
            None => w.store.day_board(&w.hr(), query).await,
            Some(units) => {
                let access = department(w.workplaces[0], units.clone());
                w.store.day_board_with_access(&w.hr(), query, access).await
            }
        }
        .unwrap();
        let rows = board.groups.into_iter().flat_map(|g| g.rows);
        for mut row in rows.filter(|r| r.employee_id == who) {
            // The board says on the row what a person's month says on the day.
            row.day.month_state = Some(row.month_state);
            assert!(days.insert(date, row.day).is_none(), "one row a day");
        }
    }
    days
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_mid_month_move_is_judged_alike_on_every_screen_and_in_the_close(owner: PgPool) {
    let w = moved(owner).await;
    let caller = w.hr();
    let mover = w.people[0];

    // Saved overtime takes the very window the board shows open, on a day before the move.
    let day = boards(&w, mover, None).await.remove(&BEFORE_MOVE).unwrap();
    let open = day
        .intervals
        .iter()
        .find(|i| i.category == IntervalCategory::Overtime)
        .unwrap();
    let approval = OvertimeDecisionInput {
        work_date: BEFORE_MOVE,
        from_minutes: i32::from(open.start),
        to_minutes: i32::from(open.end),
        reason: "Signed shift evidence".to_owned(),
        action: OvertimeAction::PostApproved,
        non_work: None,
        cancels_id: None,
    };
    w.store
        .decide_overtime(&caller, mover, &key(), approval, allow)
        .await
        .unwrap();

    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    w.store.close_month(&caller, close).await.unwrap();
    let grid = w.store.month_grid(&caller, month()).await.unwrap();
    for who in [w.people[0], w.people[1]] {
        let board = boards(&w, who, None).await;
        let person = w
            .store
            .person_month(&caller, who, "2026-10".into())
            .await
            .unwrap();
        for day in &person.days {
            assert_eq!(
                serde_json::to_value(&board[&day.date]).unwrap(),
                serde_json::to_value(day).unwrap(),
                "the board and the person's month on {}",
                day.date
            );
        }
        let shown: Judged = board.iter().map(|(d, day)| (*d, judged(day))).collect();
        assert_eq!(shown.len(), 31);
        let frozen: Vec<(Date, i32, i32)> = sqlx::query_as(
            "SELECT work_date, scheduled_minutes, overtime + overtime_night + holiday_overtime + holiday_overtime_night \
             FROM attendance_close_snapshot_days WHERE employee_id=$1",
        )
        .bind(who)
        .fetch_all(&w.owner)
        .await
        .unwrap();
        let frozen: Judged = frozen
            .into_iter()
            .map(|(d, planned, over)| {
                let minutes = |m: i32| u32::try_from(m).unwrap();
                (d, (minutes(planned), minutes(over)))
            })
            .collect();
        assert_eq!(shown, frozen, "the board and the close");
        let totals = grid
            .rows
            .iter()
            .find(|r| r.employee_id == who)
            .unwrap()
            .totals;
        assert_eq!(
            (totals.planned_minutes, totals.overtime_minutes),
            shown
                .values()
                .fold((0, 0), |sum, day| (sum.0 + day.0, sum.1 + day.1)),
            "the grid"
        );
    }

    // The site's hours until the move and afternoons from it; a colleague who stayed keeps the site's.
    let [mine, theirs] = [
        boards(&w, w.people[0], None).await,
        boards(&w, w.people[1], None).await,
    ];
    for (date, planned) in [(BEFORE_MOVE, 480), (AFTER_MOVE, 300)] {
        assert_eq!(judged(&mine[&date]).0, planned, "{date}");
        assert_eq!(judged(&theirs[&date]).0, 480, "{date}");
    }

    // A reader of the new department alone gets those same figures, from the move on.
    let reader = boards(&w, mover, Some(vec![w.team])).await;
    assert_eq!(reader.keys().next(), Some(&MOVED_ON));
    assert_eq!(reader.len(), 18);
    for (date, day) in &reader {
        assert_eq!(judged(day), judged(&mine[date]), "{date}");
    }
}
