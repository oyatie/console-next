// SPDX-License-Identifier: LicenseRef-Proprietary
//! Departments of a single site. Each day belongs to the department the person was in on it, to
//! read as to write and to decide; a day nothing dated speaks of belongs to the one on record.
use super::save::scheduled;
use super::support::{TestAccessFuture, TestReads, World, seed, world};
use console_attendance_adapter_postgres::{
    BoardQuery, BoardReadAccess, BoardReadTarget, GridQuery, ScheduleStoreError,
};
use sqlx::{PgPool, Postgres, Transaction};
use time::macros::date;
use uuid::Uuid;

pub(super) fn department(
    site: Uuid,
    units: Vec<Uuid>,
) -> impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> + Send + 'static
{
    move |_| {
        Box::pin(async move {
            let access: BoardReadAccess = Box::new(move |target| {
                Ok(match target {
                    BoardReadTarget::Scope(_, id) => id == site,
                    BoardReadTarget::Department { workplace, unit } => {
                        workplace == site && units.contains(&unit)
                    }
                    BoardReadTarget::Person { .. }
                    | BoardReadTarget::Position(..)
                    | BoardReadTarget::PeriodLocks => false,
                })
            });
            Ok(access)
        })
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn each_day_is_read_by_the_department_held_on_it(owner: PgPool) {
    let w = world(owner).await;
    let [mover, missing, away] = w.people;
    let site = w.workplaces[0];
    let (old, current) = (w.dept, w.team);
    let caller = w.hr();
    seed(&w.owner, format!(
        "UPDATE employees SET org_unit_id='{current}' WHERE id='{away}';
         INSERT INTO employee_lifecycle_events
           (org_id, employee_id, event_type, to_status, from_org_unit_id, to_org_unit_id,
            effective_date, comment, created_by, state, cancelled_at)
         VALUES ('{org}', '{mover}', 'ONBOARD', 'ACTIVE', NULL, '{old}', '2020-01-02', 'hire', '{admin}', 'APPLIED', NULL),
                ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{old}', '{current}', '2026-11-16', 'move', '{admin}', 'APPLIED', NULL),
                ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{current}', '{old}', '2026-11-18', 'cancel', '{admin}', 'CANCELLED', now()),
                ('{org}', '{away}', 'ONBOARD', 'ACTIVE', NULL, '{current}', '2020-01-02', 'stale', '{admin}', 'APPLIED', NULL)",
        org=w.org, admin=w.admin,
    )).await;
    let query = GridQuery {
        month: "2026-11".to_owned(),
        limit: 1,
        ..Default::default()
    };
    let allowed = || department(site, vec![current]);
    let page = |cursor| {
        let query = GridQuery {
            unit_id: Some(current),
            workplace_id: Some(site),
            cursor,
            ..query.clone()
        };
        w.store.month_grid_with_access(&caller, query, allowed())
    };
    let grid = page(None).await.unwrap();
    assert_eq!(grid.people_total, 2);
    // No history at all: every day is the department's on record.
    assert_eq!(grid.rows[0].employee_id, missing);
    assert_eq!(grid.rows[0].cells.len(), 30);
    assert_eq!(grid.next_cursor, Some(missing.to_string()));
    let grid = page(Some(missing)).await.unwrap();
    assert!(grid.next_cursor.is_none());
    assert_eq!(grid.rows[0].employee_id, mover);
    assert_eq!(grid.rows[0].cells.len(), 15);
    assert!(
        grid.rows[0]
            .cells
            .iter()
            .all(|c| c.date >= date!(2026 - 11 - 16))
    );
    for (day, count) in [(date!(2026 - 11 - 15), 1), (date!(2026 - 11 - 16), 2)] {
        let board = w
            .store
            .day_board_with_access(
                &caller,
                BoardQuery {
                    date: Some(day),
                    ..Default::default()
                },
                allowed(),
            )
            .await
            .unwrap();
        assert_eq!(board.ledger.people, count);
    }
    // At another workplace: the department on record there is not the one at this site.
    assert!(matches!(
        w.store
            .person_month_with_access(&caller, away, query.month.clone(), allowed())
            .await,
        Err(ScheduleStoreError::Forbidden)
    ));
    let card = w
        .store
        .person_month_with_access(&caller, mover, query.month.clone(), allowed())
        .await
        .unwrap();
    let days: Vec<_> = card.days.iter().map(|d| d.date).collect();
    let shown: Vec<_> = grid.rows[0].cells.iter().map(|c| c.date).collect();
    assert_eq!(days, shown);
    // The department they left keeps the days they spent there, under its own name.
    let old_only = w
        .store
        .month_grid_with_access(&caller, query.clone(), department(site, vec![old]))
        .await
        .unwrap();
    assert_eq!(old_only.people_total, 1);
    assert_eq!(old_only.rows[0].employee_id, mover);
    let before: Vec<_> = old_only.rows[0].cells.iter().map(|c| c.date).collect();
    assert_eq!(before.len(), 15);
    assert!(before.iter().all(|date| *date < date!(2026 - 11 - 16)));
    for (row, unit) in [(&old_only.rows[0], old), (&grid.rows[0], current)] {
        let name: Option<String> = sqlx::query_scalar(
            "SELECT attributes->>'name' FROM org_unit_revisions WHERE org_unit_id = $1",
        )
        .bind(unit)
        .fetch_one(&w.owner)
        .await
        .unwrap();
        assert_eq!(row.unit_name, name);
    }
    let both = w
        .store
        .person_month_with_access(
            &caller,
            mover,
            query.month,
            department(site, vec![old, current]),
        )
        .await
        .unwrap();
    assert_eq!(both.days.len(), 30);
}

/// What a month asks to be done: the totals of every row the reader has.
async fn asked(w: &World, units: Option<Vec<Uuid>>) -> (i64, i64) {
    let query = GridQuery {
        month: "2026-10".to_owned(),
        limit: 100,
        ..Default::default()
    };
    let caller = w.hr();
    let grid = match units {
        None => w.store.month_grid(&caller, query).await,
        Some(units) => {
            let access = department(w.workplaces[0], units);
            w.store.month_grid_with_access(&caller, query, access).await
        }
    }
    .unwrap();
    let summary = grid.summary.unwrap();
    (summary.blocking_count, summary.decision_count)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_days_of_a_dissolved_department_stay_open_for_whoever_reads_the_company(owner: PgPool) {
    let w = scheduled(owner).await;
    let (old, current) = (w.dept, w.team);
    seed(&w.owner, format!(
        "INSERT INTO employee_lifecycle_events
           (org_id, employee_id, event_type, to_status, from_org_unit_id, to_org_unit_id,
            effective_date, comment, created_by, state)
         VALUES ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{old}', '{current}', '2026-10-14', 'move', '{admin}', 'APPLIED');
         DELETE FROM employment_assignments WHERE employee_id = '{elsewhere}'",
        org = w.org, admin = w.admin, mover = w.people[0], elsewhere = w.people[2],
    )).await;
    let whole = asked(&w, None).await;
    let (before, since) = (
        asked(&w, Some(vec![old])).await,
        asked(&w, Some(vec![current])).await,
    );
    assert!(before.0 > 0, "days before the move wait for a record");
    assert_eq!(whole, (before.0 + since.0, before.1 + since.1));
    seed(&w.owner, format!(
        "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         SELECT org_id, org_unit_id, version + 1, gen_random_uuid(), actor_id, payload_digest, attributes || '{{\"status\": \"dissolved\"}}', receipt \
         FROM org_unit_revisions WHERE org_unit_id = '{old}' ORDER BY version DESC LIMIT 1",
    )).await;
    assert_eq!(asked(&w, None).await, whole);
}
