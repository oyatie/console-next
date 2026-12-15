// SPDX-License-Identifier: LicenseRef-Proprietary
//! A corrected hire date moves the first placement (legal entity and workplace assignment) of the employment,
//! earlier or later, so readers that ask "placed on this day" (the worker register, the payroll
//! roster's month) find the person from the corrected date. History is kept: the moved row is
//! superseded, never rewritten, and a row already superseded is never moved again.

use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::statutory::RegisterQuery;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use super::fixture::{Fixture, fixture};
use super::hire_follow::{correct_hire, hire, operate, site};

/// Every assignment of the person, oldest first: (from, to, superseded).
async fn rows(pool: &PgPool, employee: Uuid) -> Vec<(Date, Option<Date>, bool)> {
    sqlx::query_as(
        "SELECT valid_from, valid_to, superseded_at IS NOT NULL FROM employment_assignments \
         WHERE employee_id = $1 ORDER BY created_at, valid_from",
    )
    .bind(employee)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// On the worker register of `site` as of `on`.
async fn registered(f: &Fixture, site: Uuid, employee: Uuid, on: Date) -> bool {
    let query = RegisterQuery {
        workplace_id: site,
        as_of: on.to_string(),
        after: None,
        limit: None,
    };
    let page =
        f.hr.worker_register(f.principal.clone(), query)
            .await
            .unwrap();
    page.items.iter().any(|r| r.employee_id == employee)
}

/// Placed in the legal entity for the month holding `on`, as the payroll roster asks it.
async fn rostered(pool: &PgPool, site: Uuid, employee: Uuid, on: Date) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employment_assignments a WHERE a.employee_id = $1 \
           AND a.legal_entity_id = $2 AND a.superseded_at IS NULL \
           AND a.valid_from <= (date_trunc('month', $3::date) + interval '1 month - 1 day')::date \
           AND (a.valid_to IS NULL OR a.valid_to > date_trunc('month', $3::date)::date))",
    )
    .bind(employee)
    .bind(site)
    .bind(on)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn moved(pool: PgPool, operating: bool, by_days: i64) {
    let f = fixture(pool.clone()).await;
    let site = site(&f, &pool).await;
    if operating {
        operate(&f, &pool).await;
    }
    let today = today_kst();
    let entered = today - Duration::days(100);
    let corrected = entered + Duration::days(by_days);
    let employee = hire(&f, &pool, "hire-follow-placed", site, &entered.to_string()).await;
    let between = entered.min(corrected) + Duration::days(by_days.abs() / 2);

    correct_hire(&f, &pool, employee, &corrected.to_string())
        .await
        .unwrap();

    assert_eq!(
        rows(&pool, employee).await,
        vec![(entered, None, true), (corrected, None, false)],
        "the entered placement is kept as history; the live one starts on the corrected date"
    );
    assert_eq!(
        registered(&f, site, employee, between).await,
        by_days < 0,
        "the register between the two starts"
    );
    assert!(
        rostered(&pool, site, employee, corrected).await,
        "the month of the new start"
    );
    assert_eq!(
        rostered(&pool, site, employee, entered).await,
        by_days < 0,
        "the month of the entered start"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_backdated_hire_date_places_the_person_from_it_in_setup(pool: PgPool) {
    moved(pool, false, -60).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_backdated_hire_date_places_the_person_from_it_in_operation(pool: PgPool) {
    moved(pool, true, -60).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_hire_date_places_the_person_from_it_in_setup(pool: PgPool) {
    moved(pool, false, 45).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_hire_date_places_the_person_from_it_in_operation(pool: PgPool) {
    moved(pool, true, 45).await;
}

/// A transfer closed the first placement: its closed live copy moves, the superseded original and
/// the transfer stay; a hire date on or after the transfer is refused.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transferred_first_placement_moves_only_its_live_copy(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let site = site(&f, &pool).await;
    let today = today_kst();
    let entered = today - Duration::days(100);
    let transfer = today - Duration::days(30);
    let employee = hire(&f, &pool, "hire-follow-moved", site, &entered.to_string()).await;
    // The transfer as the entity writer records it: supersede, copy closed, open the new row.
    let mut tx = pool.begin().await.unwrap();
    for sql in [
        "SET LOCAL session_replication_role = replica",
        "UPDATE employment_assignments SET superseded_at = now() WHERE employee_id = $1",
        "INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,valid_to,cause,command_id) \
         SELECT org_id,employee_id,legal_entity_id,workplace_id,valid_from,$2,cause,gen_random_uuid() FROM employment_assignments WHERE employee_id = $1",
        "INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) \
         SELECT org_id,employee_id,legal_entity_id,workplace_id,$2,'MIGRATION',gen_random_uuid() FROM employment_assignments WHERE employee_id = $1 AND superseded_at IS NOT NULL",
    ] {
        let q = sqlx::query(sql);
        let q = if sql.starts_with("SET") {
            q
        } else {
            q.bind(employee).bind(transfer)
        };
        q.execute(tx.as_mut()).await.unwrap();
    }
    tx.commit().await.unwrap();

    let refused = correct_hire(&f, &pool, employee, &transfer.to_string())
        .await
        .unwrap_err();
    assert_eq!(
        refused.code, "hire_date_after_first_placement_end",
        "{refused:?}"
    );

    let corrected = entered - Duration::days(60);
    correct_hire(&f, &pool, employee, &corrected.to_string())
        .await
        .unwrap();
    assert_eq!(
        rows(&pool, employee).await,
        vec![
            (entered, None, true),
            (entered, Some(transfer), true),
            (transfer, None, false),
            (corrected, Some(transfer), false),
        ]
    );
}
