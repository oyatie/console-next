// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nothing is missing before a company starts, nor in set-up a schedule before its first: no mark on the sheet or the
//! board, and the close names those days instead of refusing them. From then on every day is owed again.

use std::collections::{BTreeMap, BTreeSet};

use console_attendance_adapter_postgres::{BoardQuery, GridQuery};
use console_attendance_application::records::UndoInput;
use console_attendance_application::records_read::DayBoard;
use console_attendance_application::{CloseMonth, DaysBeforeStart};
use console_attendance_domain::records::Mark;
use console_attendance_domain::schedule::Level;
use sqlx::PgPool;
use time::{Date, macros::date};

use super::close_marks::marks as blocking;
use super::own_uncounted::clocks;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, key, name_everybody, office, seed, today, world};

/// The company still sets itself up.
async fn in_setup(w: &World) {
    let org = w.org;
    seed(
        &w.owner,
        format!(
            "UPDATE tenant_phase SET phase = 'SETUP', go_live_at = NULL, go_live_by = NULL, go_live_preview_digest = NULL \
             WHERE org_id = '{org}'"
        ),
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

/// What somebody presses on their own clock is kept apart from the entries of the sheet: that day is theirs to be
/// recorded, and nobody else's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_before_the_start_is_owed_by_whoever_pressed_their_clock_on_it(owner: PgPool) {
    let w = scheduled(owner).await;
    live_at(&w, "2026-10-13 00:00+09").await;
    assert_eq!(close(&w, "2026-09").await.0, []);
    let tuesday = date!(2026 - 10 - 06);
    clocks(&w, 0, tuesday, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    let mut early = marked(&w, "2026-10").await;
    early.retain(|(_, day), _| *day < date!(2026 - 10 - 13));
    assert_eq!(early, [((0, tuesday), vec![Mark::NoRecord])].into());
    let (held, before) = close(&w, "2026-10").await;
    // Without the day pressed: six work days of two people, and all twelve days of the one without a schedule.
    assert_eq!(before, Some(2 * 6 + 12 - 1));
    assert!(held.iter().any(|(mark, _)| *mark == Some(Mark::NoRecord)));
}

/// What holds the close of an operating company is on the sheet, by the same mark and as often, before its first
/// schedule as after it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_operating_companys_sheet_marks_every_day_that_holds_its_close(owner: PgPool) {
    let w = world(owner).await;
    let shown = async || {
        let mut counts = BTreeMap::<_, i64>::new();
        for mark in marked(&w, "2026-09").await.into_values().flatten() {
            *counts.entry(Some(mark)).or_default() += 1;
        }
        counts.into_iter().collect::<Vec<_>>()
    };
    let all = vec![(Some(Mark::NoSchedule), 90)];
    assert_eq!(close(&w, "2026-09").await, (all.clone(), None));
    assert_eq!(shown().await, all);

    first_schedule(&w, date!(2026 - 09 - 21)).await;
    let (held, before) = close(&w, "2026-09").await;
    assert_eq!((shown().await, before), (held.clone(), None));
    // The others for the month, and the one who has it now for the days before.
    assert!(held.contains(&(Some(Mark::NoSchedule), 80)));
}

/// The first person has a schedule from `from` on, the first of the company.
async fn first_schedule(w: &World, from: Date) {
    let office = office("Office");
    let created = w.store.create_pattern(&w.hr(), &key(), office).await;
    let input = assign(Level::Person, w.people[0], created.unwrap().0.id, from);
    let assigned = w.store.assign_schedule(&w.hr(), &key(), input).await;
    assigned.unwrap();
}

/// The month under way of a company in set-up shows no mark for the schedule nobody has yet, and nothing the sheet
/// leaves unsaid holds its close.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_set_up_a_schedule_is_missing_only_once_the_company_has_one(owner: PgPool) {
    let w = world(owner).await;
    in_setup(&w).await;
    let month = today().to_string()[..7].to_owned();
    assert_eq!(marked(&w, &month).await, BTreeMap::new());
    let days = i64::from(today().month().length(today().year()));
    assert_eq!(close(&w, &month).await, (vec![], Some(3 * days)));
    first_schedule(&w, today()).await;
    let marks = marked(&w, &month).await;
    assert_eq!(marks[&(1, today())], [Mark::NoSchedule]);
    assert!(marks.keys().all(|(who, day)| *who > 0 && *day >= today()));
}

/// The close names who has nothing recorded before the start, and for which days. A month that was over by then has
/// nothing to close while the company sets itself up; in operation its first pay run may need it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_close_names_the_people_and_days_before_the_start(owner: PgPool) {
    let w = scheduled(owner).await;
    name_everybody(&w.owner).await;
    live_at(&w, "2026-10-13 00:00+09").await;
    let input = |month: &str| CloseMonth {
        month: month.into(),
        branch_scope: None,
        attest: true,
    };
    let october = w.store.close_checks(&w.hr(), &input("2026-10")).await;
    let october = october.unwrap();
    assert!(!october.nothing_recorded);
    let lines = october.before_start;
    let of = |who: usize| {
        let names = |s: &&DaysBeforeStart| s.named.iter().any(|n| n.employee_id == w.people[who]);
        lines.iter().find(names).unwrap()
    };
    let (first, last) = (date!(2026 - 10 - 01), date!(2026 - 10 - 12));
    let line = of(0);
    assert_eq!((line.from, line.to, line.people), (first, last, 2));
    let named: BTreeSet<_> = line.named.iter().map(|n| n.employee_id).collect();
    assert_eq!(named, w.people[..2].iter().copied().collect());
    assert!(line.named.iter().all(|n| !n.name.is_empty()));
    let line = of(2);
    assert_eq!(
        (line.from, line.to, line.days, line.people),
        (first, last, 12, 1)
    );
    assert_eq!(lines.len(), 2);

    let september = async || {
        let read = w.store.close_checks(&w.hr(), &input("2026-09")).await;
        let read = read.unwrap();
        let people: i64 = read.before_start.iter().map(|s| s.people).sum();
        (read.can_close, read.nothing_recorded, people)
    };
    assert_eq!(september().await, (true, false, 3));
    in_setup(&w).await;
    assert_eq!(september().await, (true, true, 3));
    let day = date!(2026 - 09 - 15);
    clocks(&w, 0, day, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    assert_eq!(september().await, (false, false, 3));
}
