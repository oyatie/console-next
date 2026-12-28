// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month closes only when the grid holds no blocking mark in the close's scope, and the refusal names them.

use console_attendance_adapter_postgres::{AttendanceStoreError, BoardQuery, GridQuery};
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_attendance_application::{CloseCheckRead, CloseMonth};
use console_attendance_domain::records::Mark;
use sqlx::PgPool;
use time::macros::date;
use time::{Duration, OffsetDateTime};

use super::declared::{allow, day};
use super::declared_holds::payroll_holds_of;
use super::open_shift::approve_night;
use super::own_month::record;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, future, key, rows, seed, today, world};

pub(super) fn marks(checks: &[CloseCheckRead]) -> Vec<(Option<Mark>, bool, Option<String>)> {
    checks
        .iter()
        .filter(|c| c.key == "blocking_marks")
        .map(|c| (c.mark, c.ok, c.note.clone()))
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unscheduled_people_hold_the_close_and_the_refusal_names_the_mark(owner: PgPool) {
    let w = world(owner).await;
    let close = CloseMonth {
        month: "2026-09".into(),
        branch_scope: None,
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &close).await.unwrap();
    assert!(!preflight.can_close);
    // Three placed people, thirty days each, none with a schedule.
    assert_eq!(
        marks(&preflight.checks),
        [(Some(Mark::NoSchedule), false, Some("90".into()))]
    );
    let seoul = CloseMonth {
        branch_scope: Some(w.branches[1]),
        ..close.clone()
    };
    let scoped = w.store.close_checks(&w.hr(), &seoul).await.unwrap();
    assert_eq!(
        marks(&scoped.checks),
        [(Some(Mark::NoSchedule), false, Some("30".into()))],
        "a workplace close counts only the people placed there"
    );
    match w.store.close_month(&w.hr(), close).await {
        Err(AttendanceStoreError::CloseBlocked(failing)) => assert_eq!(
            marks(&failing),
            [(Some(Mark::NoSchedule), false, Some("90".into()))]
        ),
        other => panic!("expected the close to be refused, got {other:?}"),
    }
    assert_eq!(rows(&w, "attendance_month_closes").await, 0);
    assert_eq!(rows(&w, "period_locks").await, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scheduled_workplace_closes_while_an_unscheduled_one_still_blocks_the_organization(
    owner: PgPool,
) {
    let w = scheduled(owner).await;
    // A month still ahead has no missing record, so only the schedule decides.
    let month = future().to_string()[..7].to_owned();
    let tree = w.store.schedule_tree(&w.hr(), None).await.unwrap();
    let node = tree.nodes.iter().find(|n| n.id == w.workplaces[0]).unwrap();
    assert_ne!(node.id, w.branches[0]);
    assert_eq!(node.branch_id, Some(w.branches[0]));
    let wrong_id = CloseMonth {
        month: month.clone(),
        branch_scope: Some(node.id),
        attest: true,
    };
    assert!(matches!(
        w.store.close_checks(&w.hr(), &wrong_id).await,
        Err(AttendanceStoreError::NotFound)
    ));
    assert!(matches!(
        w.store.close_month(&w.hr(), wrong_id).await,
        Err(AttendanceStoreError::NotFound)
    ));
    let pyeongtaek = CloseMonth {
        month: month.clone(),
        branch_scope: node.branch_id,
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &pyeongtaek).await.unwrap();
    assert!(preflight.can_close, "{:?}", preflight.checks);
    assert_eq!(marks(&preflight.checks), [(None, true, Some("0".into()))]);
    let organization = CloseMonth {
        month,
        branch_scope: None,
        attest: true,
    };
    assert!(matches!(
        w.store.close_month(&w.hr(), organization).await,
        Err(AttendanceStoreError::CloseBlocked(_))
    ));
    let closed = w.store.close_month(&w.hr(), pyeongtaek).await.unwrap();
    assert_eq!(marks(&closed.checks), [(None, true, Some("0".into()))]);
    let listed = w
        .store
        .list_closes(&w.hr(), Some(w.branches[0]), closed.month)
        .await
        .unwrap();
    assert_eq!(marks(&listed[0].checks), [(None, true, Some("0".into()))]);
}

/// The clock that stamps the approvals; the test host's can run behind it.
async fn database_now(w: &World) -> OffsetDateTime {
    sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&w.owner)
        .await
        .unwrap()
}

/// A day recorded as hours classifies itself with no schedule (eight hours regular, the rest
/// overtime approved in minutes), so its missing schedule only informs the close, as it does
/// the grid, and payroll treats its overtime as on any typed day: held while open, payable
/// once approved, never waiting for a schedule.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_typed_day_without_a_schedule_lets_the_month_close_and_its_overtime_be_paid(
    owner: PgPool,
) {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    // Seoul has no schedule, and its one person leaves after the first, so October holds one
    // person-day there: ten typed hours.
    let first = date!(2026 - 10 - 01);
    sqlx::query("UPDATE employees SET exit_on=$2 WHERE id=$1")
        .bind(w.people[2])
        .bind(first)
        .execute(&w.owner)
        .await
        .unwrap();
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 2, first, "10h")]))
        .await
        .unwrap();
    let (open, _, shown, entry) = day(&w, 2, first).await;
    assert_eq!(open, 120, "eight hours are regular and two are overtime");
    assert_eq!(shown, vec![Mark::NoSchedule, Mark::UnapprovedExcess]);

    // rls-arming: ok owner adds a dated employer rule known before the cutoffs.
    sqlx::query(
        "INSERT INTO overtime_rule_attestations
          (org_id,confirmed_on,rule_reference,worker_notice_method,recorded_by,created_at)
        VALUES ($1,'2026-09-01','Rules A','Written',$2,now() - interval '1 day')",
    )
    .bind(w.org)
    .bind(w.admin)
    .execute(&w.owner)
    .await
    .unwrap();
    let person = [w.people[2]];
    let (windows, typed) = payroll_holds_of(&w, &person, Some(database_now(&w).await)).await;
    assert!(windows.is_empty(), "no window waits for a schedule");
    assert_eq!(
        typed
            .iter()
            .map(|r| (r.work_date, r.minutes, r.settlement_state))
            .collect::<Vec<_>>(),
        [(first, 120, "HELD")],
        "open typed overtime is held as on a scheduled day"
    );
    // rls-arming: ok owner links the HR account to the first person's employee record.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[0])
        .bind(w.org)
        .bind(w.admin)
        .execute(&w.owner)
        .await
        .unwrap();
    let approve = DeclaredOvertimeDecisionInput {
        work_date: first,
        entry_id: entry,
        reason: "Supervisor confirmed the sheet".to_owned(),
        cancels_id: None,
    };
    w.store
        .decide_declared_overtime(&w.hr(), w.people[2], &key(), approve, allow)
        .await
        .unwrap();
    let (open, approved, shown, _) = day(&w, 2, first).await;
    assert_eq!((open, approved), (0, 120));
    assert_eq!(shown, vec![Mark::NoSchedule]);
    let register = w
        .store
        .overtime_decisions(&w.hr(), w.people[2], first, allow)
        .await
        .unwrap();
    assert!(register.sources.is_empty());
    assert_eq!(
        register
            .minutes_approvals
            .iter()
            .map(|a| a.minutes)
            .collect::<Vec<_>>(),
        [120]
    );
    let (windows, typed) = payroll_holds_of(&w, &person, Some(database_now(&w).await)).await;
    assert!(
        windows.is_empty() && typed.is_empty(),
        "approved, it is payable"
    );

    let seoul = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[1]),
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &seoul).await.unwrap();
    assert!(preflight.can_close, "{:?}", preflight.checks);
    assert_eq!(marks(&preflight.checks), [(None, true, Some("0".into()))]);
    let closed = w.store.close_month(&w.hr(), seoul).await.unwrap();
    assert_eq!(marks(&closed.checks), [(None, true, Some("0".into()))]);
}

/// Who is still at work is short of nothing on the sheet or the board, but their hours hold the close.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_clock_in_of_today_is_no_gap_yet_and_holds_the_close(owner: PgPool) {
    let w = scheduled(owner).await;
    let (now, month) = (today(), today().to_string()[..7].to_owned());
    // Planned until the end of tomorrow, so that they are at work whenever this runs.
    approve_night(&w, now).await;
    let entry = save(vec![cell(&w, 0, now, "0:01-")]);
    let saved = w.store.save_entries(&w.hr(), &key(), entry).await;
    saved.unwrap();

    let query = BoardQuery {
        date: Some(now),
        ..Default::default()
    };
    let board = w.store.day_board(&w.hr(), query).await.unwrap();
    assert_eq!((board.ledger.clocked_in, board.ledger.missing_out), (1, 0));
    let query = GridQuery {
        month: month.clone(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let mut rows = grid.rows.iter().filter(|r| r.employee_id == w.people[0]);
    let cells = &rows.next().unwrap().cells;
    let cell = cells.iter().find(|c| c.date == now).unwrap();
    assert!(cell.entry_id.is_some() && cell.marks.is_empty());

    let close = CloseMonth {
        month,
        branch_scope: None,
        attest: true,
    };
    let checks = w.store.close_checks(&w.hr(), &close).await.unwrap().checks;
    let still = checks.iter().find(|c| c.key == "still_working").unwrap();
    assert_eq!((still.ok, still.note.as_deref()), (false, Some("1")));
    let missing = marks(&checks)
        .into_iter()
        .filter(|(mark, ..)| *mark == Some(Mark::MissingOut));
    assert_eq!(missing.count(), 0);
}

/// On the first of a month this is the last night of the month before, whose shift ends in the new one: no mark names
/// it, and its hours would never be paid if the month closed without them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_night_shift_still_under_way_is_all_that_holds_the_month_it_began_in(owner: PgPool) {
    let w = scheduled(owner).await;
    let night = today() - Duration::days(1);
    // Nobody else is employed yet, and the first record is the company's first day.
    let alone = format!(
        "UPDATE employees SET hire_on = '{}' WHERE id <> '{}'; \
         UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = now(), go_live_by = '{}', \
           go_live_preview_digest = repeat('a', 64)",
        night + Duration::days(60),
        w.people[0],
        w.admin
    );
    seed(&w.owner, alone).await;
    approve_night(&w, night).await;
    record(&w, vec![cell(&w, 0, night, "22-")]).await;

    let close = CloseMonth {
        month: night.to_string()[..7].into(),
        branch_scope: None,
        attest: true,
    };
    let held = [("still_working".to_owned(), None, Some("1".to_owned()))];
    let only = |checks: Vec<CloseCheckRead>| {
        let open = checks.into_iter().filter(|c| !c.ok);
        assert_eq!(
            open.map(|c| (c.key, c.mark, c.note)).collect::<Vec<_>>(),
            held
        );
    };
    only(w.store.close_checks(&w.hr(), &close).await.unwrap().checks);
    match w.store.close_month(&w.hr(), close).await {
        Err(AttendanceStoreError::CloseBlocked(checks)) => only(checks),
        other => panic!("{other:?}"),
    }
}
