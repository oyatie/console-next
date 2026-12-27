// SPDX-License-Identifier: LicenseRef-Proprietary
//! Department history at a single site. The current head must never backfill a
//! missing interval, even if a reader has the employee's current department.
use super::support::{TestAccessFuture, seed, world};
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
async fn department_requires_both_ends_before_paging_and_every_history_day(owner: PgPool) {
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
    let grid = w
        .store
        .month_grid_with_access(
            &caller,
            GridQuery {
                unit_id: Some(current),
                workplace_id: Some(site),
                ..query.clone()
            },
            allowed(),
        )
        .await
        .unwrap();
    assert_eq!(grid.people_total, 1);
    assert!(grid.next_cursor.is_none());
    assert_eq!(grid.rows[0].employee_id, mover);
    assert_eq!(grid.rows[0].cells.len(), 15);
    assert!(
        grid.rows[0]
            .cells
            .iter()
            .all(|c| c.date >= date!(2026 - 11 - 16))
    );
    for (day, count) in [(date!(2026 - 11 - 15), 0), (date!(2026 - 11 - 16), 1)] {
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
    for id in [missing, away] {
        assert!(matches!(
            w.store
                .person_month_with_access(&caller, id, query.month.clone(), allowed())
                .await,
            Err(ScheduleStoreError::Forbidden)
        ));
    }
    let card = w
        .store
        .person_month_with_access(&caller, mover, query.month.clone(), allowed())
        .await
        .unwrap();
    let days: Vec<_> = card.days.iter().map(|d| d.date).collect();
    let shown: Vec<_> = grid.rows[0].cells.iter().map(|c| c.date).collect();
    assert_eq!(days, shown);
    let old_only = w
        .store
        .month_grid_with_access(&caller, query.clone(), department(site, vec![old]))
        .await
        .unwrap();
    assert_eq!(old_only.people_total, 0);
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
