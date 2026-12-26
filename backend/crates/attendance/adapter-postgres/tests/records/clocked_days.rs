// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days that were clocked and that no record holds: the grid and the board name them in an open
//! month too, so that nobody records them as scheduled unseen.
use console_attendance_adapter_postgres::BoardQuery;
use console_attendance_application::records::VoidInput;
use console_attendance_domain::records::Mark;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

use super::after_close::{board, close_september};
use super::own_month::record;
use super::own_uncounted::clocks;
use super::save::{cell, paper, scheduled};
use super::support::{TestReads, World, key, seed};

const MONDAY: Date = date!(2026 - 09 - 21);
const TUESDAY: Date = date!(2026 - 09 - 22);
const WEDNESDAY: Date = date!(2026 - 09 - 23);

/// The days the grid names, and those the board gives the clock of: the same ones.
async fn named(w: &World) -> Vec<Date> {
    let (grid, _) = board(w).await;
    let person = w.people[0];
    let row = grid.rows.iter().find(|r| r.employee_id == person).unwrap();
    let named: Vec<Date> = row
        .cells
        .iter()
        .filter(|c| c.clocked)
        .map(|c| c.date)
        .collect();
    let mut on_board = Vec::new();
    for day in [MONDAY, TUESDAY, WEDNESDAY] {
        let query = BoardQuery {
            date: Some(day),
            all_rows: true,
            ..Default::default()
        };
        let read = w.store.day_board(&w.hr(), query).await.unwrap();
        let rows = read.groups.iter().flat_map(|g| &g.rows);
        for row in rows.filter(|r| r.day.clock.is_some()) {
            assert_eq!(row.employee_id, person);
            on_board.push(day);
        }
    }
    assert_eq!(named, on_board);
    named
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_clocked_day_is_named_until_a_record_holds_it(owner: PgPool) {
    let w = scheduled(owner).await;
    assert_eq!(named(&w).await, []);

    // Three hours of the planned eight, and a clock-in alone.
    clocks(&w, 0, TUESDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 720)]).await;
    clocks(&w, 0, WEDNESDAY, &[("CLOCK_IN", 540)]).await;
    assert_eq!(named(&w).await, [TUESDAY, WEDNESDAY]);
    // It stays a question until then: no hours are counted for it.
    let (grid, _) = board(&w).await;
    let row = grid.rows.iter().find(|r| r.employee_id == w.people[0]);
    let day = row.unwrap().cells.iter().find(|c| c.date == TUESDAY);
    let day = day.unwrap();
    assert!(day.marks.contains(&Mark::NoRecord));
    assert_eq!(day.recognised, 0);

    record(
        &w,
        vec![cell(&w, 0, TUESDAY, "9-12"), cell(&w, 0, MONDAY, "=")],
    )
    .await;
    assert_eq!(named(&w).await, [WEDNESDAY]);

    // Without that record the times are in none again.
    let sql = "SELECT id FROM attendance_entries WHERE employee_id = $1 AND work_date = $2";
    let entry = sqlx::query_scalar(sql).bind(w.people[0]).bind(TUESDAY);
    let entry = entry.fetch_one(&w.owner).await.unwrap();
    let input = VoidInput {
        reason: "wrong person".into(),
        evidence: paper(),
    };
    let voided = w.store.void_entry(&w.hr(), &key(), entry, input).await;
    voided.unwrap();
    assert_eq!(named(&w).await, [TUESDAY, WEDNESDAY]);
}

/// Work on a day off that was only clocked needs somebody's decision, as it does once recorded.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn work_on_a_day_off_needs_a_decision_before_it_is_recorded_too(owner: PgPool) {
    let w = scheduled(owner).await;
    let saturday = date!(2026 - 09 - 19);
    let open = || async {
        let (grid, _) = board(&w).await;
        let row = grid.rows.iter().find(|r| r.employee_id == w.people[0]);
        let (row, summary) = (row.unwrap(), grid.summary.as_ref().unwrap());
        let day = row.cells.iter().find(|c| c.date == saturday).unwrap();
        assert_eq!(summary.decision_count, row.totals.decision);
        (day.marks.clone(), row.totals.blocking, row.totals.decision)
    };
    let (_, blocking, decision) = open().await;
    assert_eq!(decision, 0);
    clocks(&w, 0, saturday, &[("CLOCK_IN", 540), ("CLOCK_OUT", 720)]).await;
    assert_eq!(open().await, (vec![], blocking, 1));
    record(&w, vec![cell(&w, 0, saturday, "9-12")]).await;
    assert_eq!(open().await, (vec![Mark::WorkOnRestDay], blocking, 1));
}

/// Clocked after the close, the same work waits for pay, and is not counted a second time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn work_on_a_day_off_after_the_close_is_counted_once(owner: PgPool) {
    let w = scheduled(owner).await;
    let lock = close_september(&w).await;
    let before =
        format!("UPDATE period_locks SET locked_at='2026-09-18 08:00+09' WHERE id='{lock}'");
    seed(&w.owner, before).await;
    let saturday = date!(2026 - 09 - 19);
    clocks(&w, 0, saturday, &[("CLOCK_IN", 540), ("CLOCK_OUT", 720)]).await;
    let (grid, waiting) = board(&w).await;
    let waiting: Vec<_> = waiting
        .into_iter()
        .map(|(_, day, late)| (day, late.owed))
        .collect();
    assert_eq!(waiting, [(saturday, true)]);
    assert_eq!(grid.summary.unwrap().decision_count, 0);
}
