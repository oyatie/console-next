// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! Lookups that return one row per call are planned as one. At a set-returning function's default
//! of a thousand rows, lateral joins over them multiply estimates past Postgres's JIT thresholds,
//! and every platform tenant read paid for compiling the statement.
use sqlx::PgPool;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[sqlx::test(migrator = "MIGRATOR")]
async fn platform_tenant_lookups_are_planned_as_the_one_row_they_return(pool: PgPool) {
    let planned: Vec<(String, i32)> = sqlx::query_as(
        "SELECT proname::text, prorows::int4 FROM pg_proc WHERE oid IN \
         ('public.platform_get_organization(uuid)'::regprocedure, \
          'public.platform_tenant_facts(uuid)'::regprocedure) ORDER BY proname",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        planned,
        [
            ("platform_get_organization".to_owned(), 1),
            ("platform_tenant_facts".to_owned(), 1)
        ]
    );
}
