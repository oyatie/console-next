// SPDX-License-Identifier: LicenseRef-Proprietary
//! A day off work by right, approved leave or a leave of absence, owes no record and no schedule on the grid, the
//! board and the close.

use console_attendance_adapter_postgres::{BoardQuery, GridQuery};
use console_attendance_application::CloseMonth;
use console_attendance_domain::records::{Mark, OffWork};
use console_attendance_domain::schedule::DayKind;
use sqlx::PgPool;
use time::macros::date;

use super::close_marks::marks;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, key, seed, world};
use super::unscheduled::planned_once;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leave_of_absence_owes_no_schedule_on_the_grid_the_board_or_the_close(owner: PgPool) {
    let w = world(owner).await;
    let (away, worked, back) = (
        date!(2026 - 09 - 11),
        date!(2026 - 09 - 14),
        date!(2026 - 09 - 21),
    );
    let (org, admin, kim) = (w.org, w.admin, w.people[0]);
    // Nobody has a schedule in September; the first person is on a leave of absence for ten of its days and records
    // time on one of them.
    planned_once(&w).await;
    seed(
        &w.owner,
        format!(
            "INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,from_status,to_status,effective_date,leave_type,comment,created_by,state) VALUES \
             ('{org}','{kim}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','{away}','PERSONAL','leave','{admin}','APPLIED'), \
             ('{org}','{kim}','RETURN_FROM_LEAVE','ON_LEAVE','ACTIVE','{back}',NULL,'return','{admin}','APPLIED');"
        ),
    )
    .await;
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, worked, "9-18")]))
        .await
        .unwrap();
    let grid = w
        .store
        .month_grid(
            &w.hr(),
            GridQuery {
                month: "2026-09".into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    for row in &grid.rows {
        for c in &row.cells {
            // Time recorded without a schedule is still held until one judges it.
            let excused =
                row.employee_id == kim && away <= c.date && c.date < back && c.date != worked;
            assert_eq!(
                c.marks.contains(&Mark::NoSchedule),
                !excused,
                "the grid on {}",
                c.date
            );
        }
    }
    let hr = w.hr();
    let board = |date, no_schedule_only| {
        w.store.day_board(
            &hr,
            BoardQuery {
                date: Some(date),
                no_schedule_only,
                ..Default::default()
            },
        )
    };
    let quiet = board(date!(2026 - 09 - 15), false).await.unwrap();
    assert_eq!(
        (
            quiet.ledger.people,
            quiet.ledger.no_schedule,
            quiet.ledger.on_leave
        ),
        (2, 2, 1)
    );
    assert_eq!(
        quiet.groups.iter().map(|g| g.on_leave).sum::<i64>(),
        1,
        "the groups set the person apart too"
    );
    let recorded = board(worked, false).await.unwrap();
    assert_eq!(
        (
            recorded.ledger.people,
            recorded.ledger.no_schedule,
            recorded.ledger.normal,
            recorded.ledger.on_leave
        ),
        (3, 3, 0, 0),
        "a record made without a schedule is short of one"
    );
    let groups = |f: fn(&console_attendance_application::records_read::BoardGroup) -> i64| {
        recorded.groups.iter().map(f).sum::<i64>()
    };
    assert_eq!(
        (
            groups(|g| g.people),
            groups(|g| g.no_schedule),
            groups(|g| g.normal)
        ),
        (3, 3, 0)
    );
    let issue = |b: &console_attendance_application::records_read::DayBoard| {
        b.issue_groups
            .iter()
            .find(|i| i.kind == Mark::NoSchedule)
            .map(|i| i.count)
    };
    assert_eq!(
        (issue(&quiet), issue(&recorded)),
        (Some(2), Some(3)),
        "the issue list counts the day of the leave with recorded time as short of a schedule, and no other"
    );
    let filtered = board(worked, true).await.unwrap();
    assert!(
        filtered
            .groups
            .iter()
            .flat_map(|g| &g.rows)
            .any(|r| r.employee_id == kim),
        "the no-schedule filter lists the person who recorded time"
    );
    let close = CloseMonth {
        month: "2026-09".into(),
        branch_scope: None,
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &close).await.unwrap();
    assert_eq!(
        marks(&preflight.checks),
        [(Some(Mark::NoSchedule), false, Some("81".into()))],
        "nine days of the leave of absence do not hold the close; the day with recorded time does"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn approved_leave_and_a_leave_of_absence_owe_no_record_on_the_grid_the_board_or_the_close(
    owner: PgPool,
) {
    let w = scheduled(owner).await;
    let (leave, away, back) = (
        date!(2026 - 10 - 13),
        date!(2026 - 10 - 19),
        date!(2026 - 10 - 26),
    );
    let (org, admin, branch) = (w.org, w.admin, w.branches[0]);
    let (yoon, hwang) = (w.people[0], w.people[1]);
    // The first person takes a day of approved annual leave; the second is on a leave of absence until the 26th.
    seed(
        &w.owner,
        format!(
            "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
             VALUES ('{org}','{branch}',gen_random_uuid(),'{yoon}','annual',1,'{leave}','{leave}','approved','{admin}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],1); \
             INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,from_status,to_status,effective_date,leave_type,comment,created_by,state) VALUES \
             ('{org}','{hwang}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','{away}','PERSONAL','leave','{admin}','APPLIED'), \
             ('{org}','{hwang}','RETURN_FROM_LEAVE','ON_LEAVE','ACTIVE','{back}',NULL,'return','{admin}','APPLIED');"
        ),
    )
    .await;
    let grid = w
        .store
        .month_grid(
            &w.hr(),
            GridQuery {
                month: "2026-10".into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let mut open = Vec::new();
    for row in &grid.rows {
        let who = w.people.iter().position(|p| *p == row.employee_id).unwrap();
        for c in row.cells.iter().filter(|c| c.plan_kind == DayKind::Work) {
            let why = if who == 0 && c.date == leave {
                Some(OffWork::AnnualLeave)
            } else if who == 1 && away <= c.date && c.date < back {
                Some(OffWork::LeaveOfAbsence)
            } else {
                None
            };
            assert_eq!(
                c.off_work, why,
                "the grid names why no record is owed on {}",
                c.date
            );
            if why.is_none() {
                open.push(cell(&w, who, c.date, "="));
            }
        }
    }
    let unrecorded = open.pop().unwrap();
    w.store
        .save_entries(&w.hr(), &key(), save(open))
        .await
        .unwrap();
    // On the day board a day of annual leave is a day off, and a person on a leave of absence is not counted at all.
    for (day, rest, on_leave) in [(leave, 1, 0), (away, 0, 1)] {
        let board = w
            .store
            .day_board(
                &w.hr(),
                BoardQuery {
                    date: Some(day),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(
            (
                board.ledger.rest,
                board.ledger.no_record,
                board.ledger.on_leave
            ),
            (rest, 0, on_leave),
            "the day board on {day}"
        );
        assert_eq!(
            board.ledger.people,
            w.people.len() as i64 - on_leave,
            "the head count on {day}"
        );
        let groups = |f: fn(&console_attendance_application::records_read::BoardGroup) -> i64| {
            board.groups.iter().map(f).sum::<i64>()
        };
        // A group counts its days off apart from its normal count; a person on a leave of absence is in neither.
        assert_eq!(
            (
                groups(|g| g.people),
                groups(|g| g.normal),
                groups(|g| g.rest),
                groups(|g| g.on_leave)
            ),
            (
                board.ledger.people,
                board.ledger.normal,
                board.ledger.rest,
                on_leave
            ),
            "the groups on {day}"
        );
    }
    // A plain weekend day is a day off for the two scheduled people, counted in their group's days off; the person
    // without a schedule is short of one, so nobody is normal.
    let sunday = w
        .store
        .day_board(
            &w.hr(),
            BoardQuery {
                date: Some(date!(2026 - 10 - 18)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (
            sunday.ledger.rest,
            sunday.ledger.no_schedule,
            sunday.ledger.on_leave
        ),
        (2, 1, 0)
    );
    assert_eq!(
        (
            sunday.groups.iter().map(|g| g.rest).sum::<i64>(),
            sunday.groups.iter().map(|g| g.normal).sum::<i64>()
        ),
        (2, 0)
    );
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(branch),
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &close).await.unwrap();
    assert_eq!(
        marks(&preflight.checks),
        [(Some(Mark::NoRecord), false, Some("1".into()))],
        "only the one work day nobody recorded holds the close"
    );
    w.store
        .save_entries(&w.hr(), &key(), save(vec![unrecorded]))
        .await
        .unwrap();
    let closed = w.store.close_month(&w.hr(), close).await.unwrap();
    assert_eq!(marks(&closed.checks), [(None, true, Some("0".into()))]);
}
