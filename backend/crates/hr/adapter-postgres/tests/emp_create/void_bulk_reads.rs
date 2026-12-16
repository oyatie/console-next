// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk setup delete finds the lifecycle cases of the people it cancels by index, not by reading
//! the tenant's: cancelling two people reads no more cases beside hundreds of colleagues than
//! beside a few. A cancel that read every case of the tenant for each event made the bulk request
//! quadratic in the roster.

use console_hr_adapter_postgres::HrService;
use serde_json::json;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::fixture::{Fixture, fixture};
use crate::registration_hires::hires;

/// Lifecycle case rows read in the test database so far, by sequential and index scans.
async fn rows_read(owner: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT COALESCE(sum(COALESCE(seq_tup_read, 0) + COALESCE(idx_tup_fetch, 0)), 0)::bigint \
         FROM pg_stat_user_tables WHERE relname = 'lifecycle_cases'",
    )
    .fetch_one(owner)
    .await
    .unwrap()
}

/// Publishes the connection's pending table statistics. Only the test's session user may.
async fn flush(one: &PgPool) {
    let mut conn = one.acquire().await.unwrap();
    for sql in [
        "RESET ROLE",
        "SELECT pg_stat_force_next_flush()",
        "SET ROLE console_rt",
    ] {
        sqlx::query(sql).execute(&mut *conn).await.unwrap();
    }
}

/// The lifecycle case rows a bulk setup delete of two people reads in a tenant of `people`.
async fn reads_cancelling_two_of(pool: &PgPool, people: usize) -> i64 {
    let base = fixture(pool.clone()).await;
    // One connection for the registrations and the request, so one flush publishes their reads.
    let one = PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt")
                    .execute(conn)
                    .await
                    .map(|_| ())
            })
        })
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let f = Fixture {
        hr: HrService::new(one.clone()),
        rt: one.clone(),
        ..base
    };
    let ids = hires(&f, people).await;
    // Planned on statistics, as a tenant's tables are once autovacuum has seen them.
    sqlx::query("ANALYZE lifecycle_cases")
        .execute(pool)
        .await
        .unwrap();
    flush(&one).await;
    let before = rows_read(pool).await;
    let body = serde_json::from_value(json!({ "employee_ids": &ids[..2] })).unwrap();
    let done =
        f.hr.bulk_setup_delete_employees(f.principal.clone(), body)
            .await
            .unwrap();
    assert!(done.results.iter().all(|r| r.ok), "{:?}", done.results);
    flush(&one).await;
    rows_read(pool).await - before
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_setup_delete_reads_no_more_beside_hundreds_of_colleagues_than_beside_a_few(
    pool: PgPool,
) {
    let small = reads_cancelling_two_of(&pool, 4).await;
    let large = reads_cancelling_two_of(&pool, 400).await;
    assert!(
        large < small + 50,
        "cancelling two people read {large} case rows beside 398 colleagues, {small} beside 2"
    );
}
