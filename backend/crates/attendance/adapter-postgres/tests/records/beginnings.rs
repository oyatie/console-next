// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nothing is missing before a company starts, nor a schedule before its first: no mark on the sheet or the board,
//! and the close names those days instead of refusing them. From then on every day is owed again.

use std::collections::{BTreeMap, BTreeSet};

use console_attendance_adapter_postgres::{BoardQuery, GridQuery};
use console_attendance_application::CloseMonth;
use console_attendance_application::records::UndoInput;
use console_attendance_application::records_read::DayBoard;
use console_attendance_domain::records::Mark;
use console_attendance_domain::schedule::Level;
use sqlx::PgPool;
use time::{Date, macros::date};

use super::close_marks::marks as blocking;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, key, office, seed, world};

/// The company still sets itself up.
async fn in_setup(w: &World) {
    let org = w.org;
    seed(
        &w.owner,
        format!("UPDATE tenant_phase SET phase = 'SETUP' WHERE org_id = '{org}'"),
    )
    .await;
}

/// It began to operate at `at`.
async fn live_at(w: &World, at: &str) {
    let (org, admin) = (w.org, w.admin);
    seed(
        &w.owner,
        format!(
            "UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = '{at}', go_live_by = '{admin}', \
             go_live_preview_digest = repeat('a', 64) WHERE org_id = '{org}'"
        ),
    )
    .await;
}

/// The marks of the month's sheet by person and day.
async fn marked(w: &World, month: &str) -> BTreeMap<(usize, Date), Vec<Mark>> {
    let query = GridQuery {
        month: month.into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let who = |id| w.people.iter().position(|p| *p == id).unwrap();
    grid.rows
        .into_iter()
        .flat_map(|r| {
            let who = who(r.employee_id);
            r.cells.into_iter().map(move |c| ((who, c.date), c.marks))
        })
        .filter(|(_, marks)| !marks.is_empty())
        .collect()
}

/// What a close of the month says of the days it is short of, and of the ones before the start.
async fn close(w: &World, month: &str) -> (Vec<(Option<Mark>, i64)>, Option<i64>) {
    let input = CloseMonth {
        month: month.into(),
        branch_scope: None,
        attest: true,
    };
    let checks = w.store.close_checks(&w.hr(), &input).await.unwrap().checks;
    let held = blocking(&checks).into_iter().filter(|(_, ok, _)| !ok);
    let before = checks.iter().find(|c| c.key == "before_start").map(|c| {
        assert_eq!((c.ok, c.warn), (true, Some(true)));
        c.note.as_ref().unwrap().parse().unwrap()
    });
    let held = held.map(|(mark, _, note)| (mark, note.unwrap().parse().unwrap()));
    (held.collect(), before)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_in_set_up_owes_nothing_until_its_first_record(owner: PgPool) {
    let w = scheduled(owner).await;
    in_setup(&w).await;
    assert_eq!(marked(&w, "2026-10").await, BTreeMap::new());
    // Two people by the days they were to work, the one without a schedule by every day.
    let worked = owed_days(&w).await;
    assert_eq!(close(&w, "2026-10").await, (vec![], Some(worked * 2 + 31)));
    let query = |date| BoardQuery {
        date: Some(date),
        ..Default::default()
    };
    let monday = date!(2026 - 10 - 12);
    let board = w.store.day_board(&w.hr(), query(monday)).await.unwrap();
    let l = board.ledger;
    assert_eq!(
        (l.people, l.pending, l.no_schedule, l.no_record, l.normal),
        (3, 2, 1, 0, 0)
    );
    assert_eq!((board.marks.blocking, board.issue_groups.len()), (0, 0));
    assert!(board.groups.iter().all(|g| g.normal == 0));
    // Each still waits for something, so nobody is folded away; on a Sunday only the one without a schedule does.
    let shown = |b: &DayBoard| {
        let groups = b.groups.iter().map(|g| (g.rows.len(), g.hidden));
        groups.collect::<BTreeSet<_>>()
    };
    assert_eq!(shown(&board), [(2, 0), (1, 0)].into());
    let sunday = query(date!(2026 - 10 - 11));
    let board = w.store.day_board(&w.hr(), sunday).await.unwrap();
    assert_eq!(shown(&board), [(0, 2), (1, 0)].into());

    // A day recorded is a day they were at work, so the ones after it are owed; taken back, none is.
    let tuesday = date!(2026 - 10 - 13);
    let (receipt, _) = w
        .store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, tuesday, "=")]))
        .await
        .unwrap();
    let after = marked(&w, "2026-10").await;
    assert_eq!(after.keys().map(|(_, day)| *day).min(), Some(tuesday));
    assert_eq!(after.get(&(0, tuesday)), None);
    assert_eq!(after[&(1, tuesday)], [Mark::NoRecord]);
    assert_eq!(after[&(2, tuesday)], [Mark::NoSchedule]);
    let undo = UndoInput {
        reason: "wrong sheet".into(),
    };
    w.store
        .undo_batch(&w.hr(), receipt.batch_id, undo)
        .await
        .unwrap();
    assert_eq!(marked(&w, "2026-10").await, BTreeMap::new());
}

/// The days of October 2026 the office pattern has at work.
async fn owed_days(w: &World) -> i64 {
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let row = grid.rows.iter().find(|r| r.employee_id == w.people[0]);
    let days = row.unwrap().cells.iter().filter(|c| c.shift.is_some());
    i64::try_from(days.count()).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_owes_its_days_from_the_korean_day_it_went_live(owner: PgPool) {
    let w = scheduled(owner).await;
    // Half past midnight on the 13th in Korea.
    live_at(&w, "2026-10-12 15:30+00").await;
    let marks = marked(&w, "2026-10").await;
    let first = |who| {
        marks
            .keys()
            .filter(|(p, _)| *p == who)
            .map(|(_, d)| *d)
            .min()
    };
    assert_eq!([0, 1, 2].map(first), [Some(date!(2026 - 10 - 13)); 3]);
    // Not one of them is counted twice.
    let (held, before) = close(&w, "2026-10").await;
    assert_eq!(
        held.iter().map(|(_, n)| n).sum::<i64>() + before.unwrap(),
        owed_days(&w).await * 2 + 31
    );
    // The month before is all before the start.
    assert_eq!(close(&w, "2026-09").await.0, []);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_day_is_marked_before_the_first_schedule_but_its_hours_still_hold_the_close(
    owner: PgPool,
) {
    let w = world(owner).await;
    assert_eq!(marked(&w, "2026-09").await, BTreeMap::new());
    let all = vec![(Some(Mark::NoSchedule), 90)];
    assert_eq!(close(&w, "2026-09").await, (all.clone(), None));

    let (p, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("Office"))
        .await
        .unwrap();
    let from = assign(Level::Person, w.people[0], p.id, date!(2026 - 09 - 21));
    w.store
        .assign_schedule(&w.hr(), &key(), from)
        .await
        .unwrap();
    // The others are short of one from the day somebody has it.
    let marks = marked(&w, "2026-09").await;
    let short: Vec<_> = marks
        .iter()
        .filter(|(_, m)| **m == [Mark::NoSchedule])
        .map(|(at, _)| *at)
        .collect();
    let days = (21..=30).map(|d| Date::from_calendar_date(2026, time::Month::September, d));
    let days: Vec<Date> = days.map(Result::unwrap).collect();
    let expected: Vec<_> = [1, 2]
        .into_iter()
        .flat_map(|who| days.iter().map(move |d| (who, *d)))
        .collect();
    assert_eq!(short, expected);
    assert!(marks.keys().all(|(_, d)| *d >= date!(2026 - 09 - 21)));
}
