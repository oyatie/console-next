// SPDX-License-Identifier: LicenseRef-Proprietary
//! A corrected hire date corrects the period it opened, never a group transfer's: the receiving
//! legal entity's worker register keeps that entity's start, and the original entity's register
//! shows the corrected date.

use console_hr_adapter_postgres::clock::today_kst;
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::fixture::fixture;
use super::hire_follow::{correct_hire, hire, site};
use super::hire_follow_reads::register_cells;

/// The register column of the hire date.
const HIRE: usize = 9;

/// A group transfer to `to` (one id names its legal entity and workplace) from `on`, as the
/// employment-period backfill records one: the first period closes the day before, a CARRIED
/// period at the receiving legal entity opens on `on`, and the placement moves there.
async fn group_transfer(pool: &PgPool, employee: Uuid, to: Uuid, on: time::Date) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    let first: Uuid = sqlx::query_scalar(
        "UPDATE employment_heads SET exit_date = $2::date - 1, exit_reason_code = 'GROUP_TRANSFER', \
         valid_to = $2::date::timestamp AT TIME ZONE 'Asia/Seoul' WHERE employee_id = $1 RETURNING id",
    )
    .bind(employee)
    .bind(on)
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    let period: Uuid = sqlx::query_scalar(
        "INSERT INTO employment_heads (org_id, valid_from, employee_id, hire_date, legal_entity_id, service_start_date, \
         severance_start_date, cause, continuity, continuity_dimensions, predecessor_employment_id) \
         SELECT org_id, $2::date::timestamp AT TIME ZONE 'Asia/Seoul', employee_id, $2, $3, service_start_date, \
         severance_start_date, 'GROUP_TRANSFER', 'CARRIED', '{\"severance\": \"CARRIED\"}', id \
         FROM employment_heads WHERE id = $1 RETURNING id",
    )
    .bind(first)
    .bind(on)
    .bind(to)
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    sqlx::query("UPDATE employment_assignments SET valid_to = $2 WHERE employee_id = $1 AND superseded_at IS NULL")
        .bind(employee)
        .bind(on)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, command_id, employment_id) \
         SELECT org_id, $1, legal_entity_id, id, $3, 'MIGRATION', gen_random_uuid(), $4 FROM workplaces WHERE id = $2",
    )
    .bind(employee)
    .bind(to)
    .bind(on)
    .bind(period)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_hire_date_keeps_a_group_transfers_start(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let (first, receiving) = (site(&f, &pool).await, site(&f, &pool).await);
    let today = today_kst();
    let entered = (today - Duration::days(400)).to_string();
    let corrected = (today - Duration::days(450)).to_string();
    let moved = today - Duration::days(100);
    let employee = hire(&f, &pool, "hire-follow-transfer", first, &entered).await;
    group_transfer(&pool, employee, receiving, moved).await;

    let cells = register_cells(&f, receiving, employee, today).await;
    assert_eq!(
        cells[HIRE],
        moved.to_string(),
        "the receiving entity's start: {cells:?}"
    );

    correct_hire(&f, &pool, employee, &corrected).await.unwrap();

    let cells = register_cells(&f, receiving, employee, today).await;
    assert_eq!(
        cells[HIRE],
        moved.to_string(),
        "a transfer keeps its own start: {cells:?}"
    );
    let before = moved - Duration::days(1);
    let cells = register_cells(&f, first, employee, before).await;
    assert_eq!(
        cells[HIRE], corrected,
        "the original entity's period follows: {cells:?}"
    );
}
