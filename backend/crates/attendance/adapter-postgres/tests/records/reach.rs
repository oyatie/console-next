// SPDX-License-Identifier: LicenseRef-Proprietary
//! A scoped reader's month, day and person reads decide access once per workplace in reach,
//! however many people the tenant holds, and still show exactly the people in reach.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use console_attendance_adapter_postgres::{
    BoardQuery, BoardReadAccess, BoardReadTarget, GridQuery, ScheduleStoreError,
};
use console_attendance_application::records::PreviewInput;
use sqlx::{PgPool, Postgres, Transaction};
use time::macros::date;
use uuid::Uuid;

use super::save::{cell, save, scheduled};
use super::support::{TestAccessFuture, key, rows, seed, world};

/// Seoul-only access that counts every decision it is asked for.
fn seoul_only(
    seoul: Uuid,
    asked: Arc<AtomicUsize>,
) -> impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> + Send + 'static
{
    move |_| {
        Box::pin(async move {
            let seen = std::sync::Mutex::new(std::collections::HashSet::new());
            let access: BoardReadAccess = Box::new(move |target| {
                assert!(
                    seen.lock().unwrap().insert(target),
                    "duplicate decision {target:?}"
                );
                if !matches!(
                    target,
                    BoardReadTarget::Department { .. }
                        | BoardReadTarget::Position(..)
                        | BoardReadTarget::PeriodLocks
                ) {
                    asked.fetch_add(1, Ordering::Relaxed);
                }
                Ok(match target {
                    BoardReadTarget::Scope(_, id) => id == seoul,
                    BoardReadTarget::Department { .. }
                    | BoardReadTarget::Position(..)
                    | BoardReadTarget::PeriodLocks => false,
                    BoardReadTarget::Person { workplace } => workplace == Some(seoul),
                })
            });
            Ok(access)
        })
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_reader_decides_each_workplace_once_however_many_people_the_tenant_holds(
    owner: PgPool,
) {
    let w = world(owner).await;
    let [pyeongtaek, seoul] = w.workplaces;
    let mover = Uuid::new_v4();
    seed(&w.owner, format!(
        "WITH added AS (INSERT INTO employees (id, org_id, company, name, position, source_filename, source_sheet, source_row, source_key, hire_date, hire_on, employee_number, employment_status) \
         SELECT gen_random_uuid(), '{org}', 'Co', 'Pyeongtaek' || n, 'Staff', 'console', 'console', n, 'reach-' || n, '2020-01-02', '2020-01-02', 'P-' || n, 'ACTIVE' FROM generate_series(1, 400) n RETURNING id) \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         SELECT '{org}', id, '{entity}', '{pyeongtaek}', '2020-01-02', 'HIRE', '{actor}', gen_random_uuid() FROM added; \
         INSERT INTO employees (id, org_id, company, name, position, source_filename, source_sheet, source_row, source_key, hire_date, hire_on, employee_number, employment_status) \
         VALUES ('{mover}', '{org}', 'Co', 'Mover', 'Staff', 'console', 'console', 1, 'reach-mover', '2020-01-02', '2020-01-02', 'M-1', 'ACTIVE'); \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, valid_to, cause, actor_id, command_id) VALUES \
         ('{org}', '{mover}', '{entity}', '{pyeongtaek}', '2020-01-02', '2026-11-16', 'HIRE', '{actor}', gen_random_uuid()), \
         ('{org}', '{mover}', '{entity}', '{seoul}', '2026-11-16', NULL, 'TRANSFER', '{actor}', gen_random_uuid());",
        org = w.org, entity = w.entity, actor = w.admin,
    )).await;
    let caller = w.seoul_hr();
    // The old workplace keeps the days spent there, and has none of a month after the transfer.
    let old_reader = |month: &str| {
        w.store.person_month_with_access(
            &caller,
            mover,
            month.to_owned(),
            seoul_only(pyeongtaek, Arc::new(AtomicUsize::new(0))),
        )
    };
    assert_eq!(old_reader("2026-10").await.unwrap().days.len(), 31);
    let november = old_reader("2026-11").await.unwrap();
    assert_eq!(november.days.last().unwrap().date, date!(2026 - 11 - 15));
    let december = old_reader("2026-12").await;
    assert!(matches!(december, Err(ScheduleStoreError::Forbidden)));
    let bound = w.workplaces.len();

    let asked = Arc::new(AtomicUsize::new(0));
    let month = w
        .store
        .month_grid_with_access(
            &caller,
            GridQuery {
                month: "2026-11".to_owned(),
                limit: 100,
                ..Default::default()
            },
            seoul_only(seoul, asked.clone()),
        )
        .await
        .unwrap();
    let mut rows: Vec<Uuid> = month.rows.iter().map(|r| r.employee_id).collect();
    rows.sort();
    let mut expected = vec![w.people[2], mover];
    expected.sort();
    assert_eq!(
        rows, expected,
        "Seoul's person and the mid-month mover, nobody else"
    );
    assert_eq!(month.people_total, 2);
    let moved = month.rows.iter().find(|r| r.employee_id == mover).unwrap();
    assert_eq!(
        moved.cells.len(),
        15,
        "the mover's Pyeongtaek half must not contribute cells or totals"
    );
    assert!(
        moved
            .cells
            .iter()
            .all(|cell| cell.date >= date!(2026 - 11 - 16))
    );
    let decisions = asked.load(Ordering::Relaxed);
    assert!(decisions <= bound, "month: {decisions} access decisions");

    for (day, people) in [(date!(2026 - 11 - 10), 1), (date!(2026 - 11 - 20), 2)] {
        let asked = Arc::new(AtomicUsize::new(0));
        let board = w
            .store
            .day_board_with_access(
                &caller,
                BoardQuery {
                    date: Some(day),
                    ..Default::default()
                },
                seoul_only(seoul, asked.clone()),
            )
            .await
            .unwrap();
        assert_eq!(board.ledger.people, people, "{day}");
        let decisions = asked.load(Ordering::Relaxed);
        assert!(decisions <= bound, "{day}: {decisions} access decisions");
    }

    let asked = Arc::new(AtomicUsize::new(0));
    let card = w
        .store
        .person_month_with_access(
            &caller,
            mover,
            "2026-11".to_owned(),
            seoul_only(seoul, asked.clone()),
        )
        .await
        .unwrap();
    assert!(
        card.days
            .iter()
            .map(|d| d.date)
            .eq(moved.cells.iter().map(|c| c.date)),
        "the mover's card holds the days of their row and no other"
    );
    // One more than the workplaces: whether the reader may see who entered a day.
    let decisions = asked.load(Ordering::Relaxed);
    assert!(
        decisions <= bound + 1,
        "person month: {decisions} access decisions"
    );
}

/// One square out of reach is refused by itself, told like somebody not there on the day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_square_out_of_reach_is_refused_alone(owner: PgPool) {
    let w = scheduled(owner).await;
    let day = date!(2026 - 10 - 06);
    let theirs = save(vec![cell(&w, 0, day, "9-18")]);
    w.store.save_entries(&w.hr(), &key(), theirs).await.unwrap();
    let seoul = w.seoul_hr();
    let cells = vec![cell(&w, 2, day, "9-18"), cell(&w, 0, day, "9-20")];
    let preview = w
        .store
        .preview_entries(
            &seoul,
            PreviewInput {
                cells: cells.clone(),
            },
        )
        .await
        .unwrap();
    assert_eq!((preview.ok, preview.refused), (1, 1));
    let refused = w.store.save_entries(&seoul, &key(), save(cells)).await;
    let Err(ScheduleStoreError::CellsRefused(refused)) = refused else {
        panic!("{refused:?}");
    };
    let refused: Vec<_> = refused.iter().map(|c| (c.employee_id, c.code)).collect();
    assert_eq!(refused, [(w.people[0], Some("not_on_roster"))]);
    assert_eq!(rows(&w, "attendance_entries").await, 1);
}

/// A save over a day that changed meanwhile says what stands there, and who typed it only to
/// whoever reads the whole company.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_changed_day_names_who_typed_it_to_the_company_alone(owner: PgPool) {
    let w = scheduled(owner).await;
    let day = date!(2026 - 10 - 06);
    let typed = || save(vec![cell(&w, 2, day, "9-18")]);
    w.store
        .save_entries(&w.hr(), &key(), typed())
        .await
        .unwrap();
    for (caller, named) in [(w.hr(), true), (w.seoul_hr(), false)] {
        let stale = w.store.save_entries(&caller, &key(), typed()).await;
        let Err(ScheduleStoreError::EntryConflict(conflicts)) = stale else {
            panic!("{stale:?}");
        };
        let current = conflicts[0].current.as_ref().unwrap();
        assert_eq!(!current.created_by_name.is_empty(), named);
    }
}
