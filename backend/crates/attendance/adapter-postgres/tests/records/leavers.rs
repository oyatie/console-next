// SPDX-License-Identifier: LicenseRef-Proprietary
//! Someone who left stays readable to the readers of each place they worked in, for the days they
//! worked there and none after: their last one until the exit, an earlier one until the move.
use std::collections::{BTreeMap, BTreeSet};

use console_attendance_adapter_postgres::{
    BoardQuery, BoardReadAccess, BoardReadTarget, GridQuery, ScheduleStoreError,
};
use console_attendance_application::Week52Read;
use console_attendance_domain::schedule::Level;
use sqlx::{PgPool, Postgres, Transaction};
use time::{Date, Duration, macros::date};
use uuid::Uuid;

use super::department::department;
use super::save::{cell, save, scheduled};
use super::support::{TestAccessFuture, World, key, seed, today};

const FIRST: Date = date!(2026 - 10 - 01);
const MOVED_ON: Date = date!(2026 - 10 - 14);
const LAST_DAY: Date = date!(2026 - 10 - 20);

/// A reader's grant: the whole of one workplace, or departments of it.
#[derive(Clone)]
enum Grant {
    Workplace(Uuid),
    Departments(Uuid, Vec<Uuid>),
}

impl Grant {
    fn load(
        self,
    ) -> impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> + Send + 'static
    {
        move |tx| match self {
            Self::Departments(site, units) => department(site, units)(tx),
            Self::Workplace(site) => Box::pin(async move {
                let access: BoardReadAccess = Box::new(move |target| {
                    Ok(match target {
                        BoardReadTarget::Scope(Level::Workplace, id) => id == site,
                        BoardReadTarget::Person { workplace } => workplace == Some(site),
                        _ => false,
                    })
                });
                Ok(access)
            }),
        }
    }
}

fn october(until: Date) -> Vec<Date> {
    let days = (0..31).map(|n| FIRST + Duration::days(n));
    days.filter(|d| *d <= until).collect()
}

/// Whose October days `grant` reads, and which; the board of every day must count the same.
async fn read(w: &World, grant: &Grant) -> BTreeMap<Uuid, Vec<Date>> {
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w
        .store
        .month_grid_with_access(&w.hr(), query, grant.clone().load())
        .await
        .unwrap();
    assert_eq!(grid.people_total, i64::try_from(grid.rows.len()).unwrap());
    let read: BTreeMap<_, Vec<_>> = grid
        .rows
        .iter()
        .map(|r| (r.employee_id, r.cells.iter().map(|c| c.date).collect()))
        .collect();
    for date in october(date!(2026 - 10 - 31)) {
        let query = BoardQuery {
            date: Some(date),
            all_rows: true,
            ..Default::default()
        };
        let board = w
            .store
            .day_board_with_access(&w.hr(), query, grant.clone().load())
            .await
            .unwrap();
        let mut on_board: Vec<_> = board
            .groups
            .iter()
            .flat_map(|g| g.rows.iter().map(|r| r.employee_id))
            .collect();
        on_board.sort_unstable();
        let on_grid: Vec<_> = read
            .iter()
            .filter(|(_, days)| days.contains(&date))
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(on_board, on_grid, "{date}");
        assert_eq!(
            board.ledger.people,
            i64::try_from(on_grid.len()).unwrap(),
            "{date}"
        );
    }
    read
}

/// The days of `who`'s October page, `None` when the grant is refused it.
async fn month(w: &World, who: Uuid, grant: &Grant) -> Option<Vec<Date>> {
    let read = w
        .store
        .person_month_with_access(&w.hr(), who, "2026-10".into(), grant.clone().load())
        .await;
    match read {
        Ok(month) => Some(month.days.iter().map(|d| d.date).collect()),
        Err(ScheduleStoreError::Forbidden) => None,
        Err(e) => panic!("{e:?}"),
    }
}

/// Two people who left on 20 October, after a move on the 14th: the first between two
/// departments of a site, the second from that site's old department to the other workplace.
/// The first was also due to move there in November, which the exit came before.
async fn left(owner: PgPool) -> World {
    let w = scheduled(owner).await;
    let [first, second, _] = w.people;
    let (dept, team, seoul) = (w.dept, w.team, w.workplaces[1]);
    // Ten hours each, two of them overtime: one before the move and one after.
    let cells = [date!(2026 - 10 - 06), date!(2026 - 10 - 19)]
        .into_iter()
        .map(|d| cell(&w, 0, d, "9-20"))
        .collect();
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    seed(&w.owner, format!(
        "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, to_status, from_org_unit_id, \
           to_org_unit_id, from_org_unit, to_org_unit, effective_date, comment, created_by) VALUES \
           ('{org}', '{first}', 'ONBOARD', 'ACTIVE', NULL, '{dept}', NULL, 'Production', '2020-01-02', 'hire', '{admin}'), \
           ('{org}', '{first}', 'TRANSFER', 'ACTIVE', '{dept}', '{team}', 'Production', 'Team 1', '{MOVED_ON}', 'move', '{admin}'), \
           ('{org}', '{second}', 'ONBOARD', 'ACTIVE', NULL, '{dept}', NULL, 'Production', '2020-01-02', 'hire', '{admin}'), \
           ('{org}', '{second}', 'TRANSFER', 'ACTIVE', '{dept}', NULL, 'Production', 'Seoul', '{MOVED_ON}', 'move', '{admin}'); \
         UPDATE employees SET org_unit_id = NULL WHERE id = '{second}'; \
         UPDATE employment_assignments SET valid_to = '{MOVED_ON}' WHERE employee_id = '{second}'; \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         VALUES ('{org}', '{second}', '{entity}', '{seoul}', '{MOVED_ON}', 'TRANSFER', '{admin}', gen_random_uuid()); \
         INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, from_status, to_status, from_org_unit, \
           to_org_unit, effective_date, comment, created_by) VALUES \
           ('{org}', '{first}', 'TERMINATE', 'ACTIVE', 'EXITED', 'Team 1', 'Team 1', '{LAST_DAY}', 'exit', '{admin}'), \
           ('{org}', '{second}', 'TERMINATE', 'ACTIVE', 'EXITED', 'Seoul', 'Seoul', '{LAST_DAY}', 'exit', '{admin}'); \
         UPDATE employees SET employment_status = 'EXITED', exit_on = '{LAST_DAY}' WHERE id IN ('{first}', '{second}'); \
         UPDATE employment_assignments SET valid_to = '{ended}' WHERE employee_id IN ('{first}', '{second}') AND valid_to IS NULL; \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         VALUES ('{org}', '{first}', '{entity}', '{seoul}', '2026-11-01', 'TRANSFER', '{admin}', gen_random_uuid());",
        org = w.org, admin = w.admin, entity = w.entity, ended = LAST_DAY + Duration::days(1),
    )).await;
    w
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leaver_stays_readable_in_the_place_they_left_from_until_their_last_day(owner: PgPool) {
    let w = left(owner).await;
    let [first, second, stayed] = w.people;
    let [site, seoul] = w.workplaces;
    let (before_move, since_move): (Vec<Date>, Vec<Date>) =
        october(LAST_DAY).into_iter().partition(|d| *d < MOVED_ON);
    let departments = |units: &[Uuid]| Grant::Departments(site, units.to_vec());

    // The department they left from, from the move on.
    let team = departments(&[w.team]);
    assert_eq!(
        read(&w, &team).await,
        BTreeMap::from([(first, since_move.clone())])
    );
    assert_eq!(month(&w, first, &team).await, Some(since_move.clone()));
    let both = departments(&[w.dept, w.team]);
    for grant in [&both, &Grant::Workplace(site)] {
        assert_eq!(
            read(&w, grant).await,
            BTreeMap::from([(first, october(LAST_DAY)), (second, before_move.clone())])
        );
        assert_eq!(month(&w, first, grant).await, Some(october(LAST_DAY)));
        // Moved away before leaving: the days until the move, and none back with the exit.
        assert_eq!(month(&w, second, grant).await, Some(before_move.clone()));
    }
    let theirs = read(&w, &Grant::Workplace(seoul)).await;
    assert_eq!(
        theirs,
        BTreeMap::from([
            (second, since_move.clone()),
            (stayed, october(date!(2026 - 10 - 31)))
        ])
    );
    let seoul_only = Grant::Workplace(seoul);
    assert_eq!(month(&w, second, &seoul_only).await, Some(since_move));
    assert_eq!(month(&w, first, &seoul_only).await, None);

    // The department both came from keeps the days until the move.
    let old = departments(&[w.dept]);
    assert_eq!(
        read(&w, &old).await,
        BTreeMap::from([(first, before_move.clone()), (second, before_move.clone())])
    );
    for who in [first, second] {
        assert_eq!(month(&w, who, &old).await, Some(before_move.clone()));
    }

    // A sibling and the same department at another site read nobody.
    for refused in [
        departments(&[Uuid::new_v4()]),
        Grant::Departments(seoul, vec![w.team]),
    ] {
        assert_eq!(read(&w, &refused).await, BTreeMap::new());
        assert_eq!(month(&w, first, &refused).await, None);
        assert_eq!(month(&w, second, &refused).await, None);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leavers_totals_hold_only_the_days_under_the_grant_and_stop_at_the_exit(owner: PgPool) {
    let w = left(owner).await;
    let grid = |month: &str, grant: Grant| {
        let query = GridQuery {
            month: month.into(),
            limit: 100,
            ..Default::default()
        };
        let (store, caller) = (w.store.clone(), w.hr());
        async move {
            store
                .month_grid_with_access(&caller, query, grant.load())
                .await
                .unwrap()
        }
    };
    let site = w.workplaces[0];
    for (units, recognised, overtime) in [
        (vec![w.team], 600, 120),
        (vec![w.dept], 600, 120),
        (vec![w.dept, w.team], 1200, 240),
    ] {
        let grid = grid("2026-10", Grant::Departments(site, units)).await;
        let row = grid.rows.iter().find(|r| r.employee_id == w.people[0]);
        let totals = row.unwrap().totals;
        assert_eq!(
            (totals.recognised, totals.overtime_minutes),
            (recognised, overtime)
        );
        let summary = grid.summary.unwrap();
        assert_eq!(summary.overtime_minutes, i64::from(overtime));
    }
    // The month after holds them for nobody.
    for grant in [
        Grant::Departments(site, vec![w.dept, w.team]),
        Grant::Workplace(site),
    ] {
        let after = grid("2026-11", grant).await;
        assert_eq!((after.people_total, after.rows.len()), (0, 0));
    }
}

/// An exit confirmed ahead of time ends the assignment after the last day and nothing else until
/// it is applied: the person is still active, has no exit date and is at the site today.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_weekly_list_drops_someone_leaving_from_the_week_after_their_last_day(owner: PgPool) {
    let w = scheduled(owner).await;
    let [leaving, colleague, elsewhere] = w.people;
    let today = today();
    let last_week =
        today + Duration::days(14 - i64::from(today.weekday().number_days_from_monday()));
    let after = last_week + Duration::days(7);
    seed(
        &w.owner,
        format!(
            "UPDATE employment_assignments SET valid_to = '{after}' WHERE employee_id = '{leaving}'"
        ),
    )
    .await;
    let hr = w.hr();
    let everyone = BTreeSet::from([leaving, colleague, elsewhere]);
    for (monday, at_site) in [
        (last_week, BTreeSet::from([leaving, colleague])),
        (after, BTreeSet::from([colleague])),
    ] {
        let listed = |rows: Vec<Week52Read>| -> BTreeSet<Uuid> {
            rows.iter().map(|r| r.employee_id).collect()
        };
        let site = Grant::Workplace(w.workplaces[0]);
        let scoped = w.store.week52_inputs(&hr, monday, None, site.load());
        assert_eq!(listed(scoped.await.unwrap()), at_site, "{monday}");
        let unscoped = w.store.week52_inputs(&hr, monday, None, |_| {
            Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
        });
        assert_eq!(listed(unscoped.await.unwrap()), everyone, "{monday}");
    }
}
