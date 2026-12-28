// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever decides overtime for one department decides it for the people placed there on that
//! day: not for another department, not for a day before somebody moved in, never for themselves.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_application::overtime::{
    DayLeftOut, DeclaredOvertimeDecisionInput, OvertimeAction, OvertimeDay, OvertimeDaysAction,
    OvertimeDaysInput, OvertimeDecisionInput,
};
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

use super::declared::{THU, TUE, WED, allow, day};
use super::department::department;
use super::save::{cell, save, scheduled};
use super::support::{World, key, rows, seed};

/// The first person joins the team on Wednesday; the second was always there.
async fn world(owner: PgPool) -> World {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    seed(&w.owner, format!(
        "UPDATE employees SET org_unit_id='{team}' WHERE id='{mover}';
         INSERT INTO employee_lifecycle_events
           (org_id, employee_id, event_type, to_status, from_org_unit_id, to_org_unit_id,
            effective_date, comment, created_by, state)
         VALUES ('{org}', '{mover}', 'ONBOARD', 'ACTIVE', NULL, '{dept}', '2020-01-02', 'hire', '{admin}', 'APPLIED'),
                ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{dept}', '{team}', '{WED}', 'move', '{admin}', 'APPLIED'),
                ('{org}', '{leader}', 'ONBOARD', 'ACTIVE', NULL, '{team}', '2020-01-02', 'hire', '{admin}', 'APPLIED')",
        org = w.org, admin = w.admin, mover = w.people[0], leader = w.people[1],
        team = w.team, dept = w.dept,
    )).await;
    w
}

/// The account becomes the second person's, who leads the team and types no hours of their own.
async fn lead(w: &World) {
    let sql = format!(
        "UPDATE users SET employee_id='{}' WHERE id='{}'",
        w.people[1], w.admin
    );
    seed(&w.owner, sql).await;
}

fn window(work_date: Date, action: OvertimeAction) -> OvertimeDecisionInput {
    OvertimeDecisionInput {
        work_date,
        from_minutes: 1080,
        to_minutes: 1140,
        reason: "Signed shift evidence".to_owned(),
        action,
        non_work: None,
        cancels_id: None,
    }
}

/// The window decided by the leader of `units`: whether the server took it or refused the right.
async fn taken(w: &World, who: usize, units: &[Uuid], cmd: OvertimeDecisionInput) -> bool {
    let access = department(w.workplaces[0], units.to_vec());
    let done = w
        .store
        .decide_overtime(&w.hr(), w.people[who], &key(), cmd, access)
        .await;
    match done {
        Ok(_) => true,
        Err(ScheduleStoreError::Forbidden) => false,
        Err(other) => panic!("{other:?}"),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leader_decides_planned_and_afterwards_on_the_days_of_their_team(owner: PgPool) {
    use OvertimeAction::{PostApproved, PriorApproved};
    let w = world(owner).await;
    let cells = [(0, TUE), (0, WED), (1, WED), (2, WED)].map(|(who, d)| cell(&w, who, d, "9-20"));
    w.store
        .save_entries(&w.hr(), &key(), save(cells.to_vec()))
        .await
        .unwrap();
    lead(&w).await;
    let later = date!(2099 - 03 - 16);
    let team = [w.team];
    for (who, cmd, expected) in [
        (0, window(WED, PostApproved), true),
        (0, window(TUE, PostApproved), false),
        (1, window(WED, PostApproved), false),
        (2, window(WED, PostApproved), false),
        (0, window(later, PriorApproved), true),
        (1, window(later, PriorApproved), false),
        (2, window(later, PriorApproved), false),
    ] {
        let name = format!("{who} {} {:?}", cmd.work_date, cmd.action);
        assert_eq!(taken(&w, who, &team, cmd).await, expected, "{name}");
    }
    // The leader of the department the person came from decides the day before the move alone.
    let old = [w.dept];
    assert!(!taken(&w, 0, &old, window(later, PriorApproved)).await);
    assert!(taken(&w, 0, &old, window(TUE, PostApproved)).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_press_of_a_leader_leaves_out_the_days_of_others(owner: PgPool) {
    let w = world(owner).await;
    let picked = [(0, TUE), (0, WED), (0, THU), (1, WED)];
    let cells = picked.map(|(who, d)| cell(&w, who, d, if d == THU { "8h+2" } else { "9-20" }));
    w.store
        .save_entries(&w.hr(), &key(), save(cells.to_vec()))
        .await
        .unwrap();
    lead(&w).await;
    let mut days = Vec::new();
    for (who, work_date) in picked {
        let (minutes, _, _, entry_id) = day(&w, who, work_date).await;
        days.push(OvertimeDay {
            employee_id: w.people[who],
            work_date,
            entry_id,
            minutes,
        });
    }
    let cmd = OvertimeDaysInput {
        action: OvertimeDaysAction::PostApproved,
        undo: false,
        days,
    };
    let done = w
        .store
        .decide_overtime_days(
            &w.hr(),
            &key(),
            cmd,
            department(w.workplaces[0], vec![w.team]),
        )
        .await
        .unwrap();
    assert_eq!((done.days, done.minutes), (2, 240));
    let out: Vec<_> = done
        .left_out
        .iter()
        .map(|o| (o.employee_id, o.work_date, o.reason))
        .collect();
    assert_eq!(
        out,
        [
            (w.people[0], TUE, DayLeftOut::NotAllowed),
            (w.people[1], WED, DayLeftOut::Own),
        ]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn typed_hours_are_approved_by_the_leader_of_that_day(owner: PgPool) {
    let w = world(owner).await;
    lead(&w).await;
    let team = || department(w.workplaces[0], vec![w.team]);
    let mut cells = [TUE, WED].map(|d| cell(&w, 0, d, "8h+2")).to_vec();
    // The leader who types hours sees what their save approves.
    cells[1].approves_minutes = 120;
    w.store
        .save_entries_approving(&w.hr(), &key(), save(cells), team())
        .await
        .unwrap();
    assert_eq!(rows(&w, "attendance_declared_overtime_approvals").await, 1);
    let ((before, ..), (after, ..)) = (day(&w, 0, TUE).await, day(&w, 0, WED).await);
    assert_eq!((before, after), (120, 0));

    let decide = |work_date, entry_id, access| {
        let cmd = DeclaredOvertimeDecisionInput {
            work_date,
            entry_id,
            reason: "Signed shift evidence".to_owned(),
            cancels_id: None,
        };
        let (store, caller, person) = (w.store.clone(), w.hr(), w.people[0]);
        async move {
            store
                .decide_declared_overtime(&caller, person, &key(), cmd, access)
                .await
        }
    };
    let entry = day(&w, 0, TUE).await.3;
    assert!(matches!(
        decide(TUE, entry, team()).await,
        Err(ScheduleStoreError::Forbidden)
    ));
    decide(TUE, entry, department(w.workplaces[0], vec![w.dept]))
        .await
        .unwrap();
    assert_eq!(day(&w, 0, TUE).await.0, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_week_split_by_a_move_shows_the_hours_of_the_other_department_as_one_sum(owner: PgPool) {
    let w = world(owner).await;
    let back = date!(2026 - 12 - 01);
    // Back in the department on a Tuesday, so the last week of November ends there.
    seed(&w.owner, format!(
        "UPDATE employees SET org_unit_id='{dept}' WHERE id='{mover}';
         INSERT INTO employee_lifecycle_events
           (org_id, employee_id, event_type, to_status, from_org_unit_id, to_org_unit_id,
            effective_date, comment, created_by, state, created_at)
         VALUES ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{team}', '{dept}', '{back}', 'move', '{admin}', 'APPLIED', now() + interval '1 second')",
        org = w.org, admin = w.admin, mover = w.people[0], team = w.team, dept = w.dept,
    )).await;
    let monday = TUE - time::Duration::days(1);
    // Monday is a public holiday, where clock times have no planned break to leave out.
    let hours = [
        (monday, "8h+2"),
        (TUE, "9-20"),
        (WED, "9-20"),
        (back, "9-20"),
    ];
    let cells = hours.map(|(d, value)| cell(&w, 0, d, value));
    w.store
        .save_entries(&w.hr(), &key(), save(cells.to_vec()))
        .await
        .unwrap();
    let months = async |units: Vec<Uuid>, month: &str| {
        let access = department(w.workplaces[0], units);
        let read = w
            .store
            .person_month_with_access(&w.hr(), w.people[0], month.into(), access)
            .await
            .unwrap();
        let named = read.days.iter().filter_map(|d| {
            let minutes = d.week_elsewhere_minutes?;
            Some((d.date, minutes))
        });
        named.collect::<Vec<_>>()
    };
    // Two days of ten hours before the move; the week the move is in, and no other.
    let since: Vec<_> = (0..5)
        .map(|n| (WED + time::Duration::days(n), 1200))
        .collect();
    assert_eq!(months(vec![w.team], "2026-10").await, since);
    assert_eq!(
        months(vec![w.dept], "2026-10").await,
        [(monday, 600), (TUE, 600)]
    );
    assert_eq!(
        months(vec![w.team], "2026-11").await,
        [(date!(2026 - 11 - 30), 600)]
    );
    assert_eq!(months(vec![w.dept, w.team], "2026-10").await, []);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn who_recorded_a_decision_is_named_to_the_company_alone(owner: PgPool) {
    let w = world(owner).await;
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, WED, "9-20")]))
        .await
        .unwrap();
    lead(&w).await;
    let cmd = window(WED, OvertimeAction::PostApproved);
    assert!(taken(&w, 0, &[w.team], cmd).await);
    let team = department(w.workplaces[0], vec![w.team]);
    let hr = w.hr();
    let own = w.store.overtime_decisions(&hr, w.people[0], WED, team);
    let all = w.store.overtime_decisions(&hr, w.people[0], WED, allow);
    for (read, named) in [(own.await, false), (all.await, true)] {
        let decisions = read.unwrap().decisions;
        assert_eq!(decisions.len(), 1);
        assert_eq!(!decisions[0].recorded_by_name.is_empty(), named);
    }
}
