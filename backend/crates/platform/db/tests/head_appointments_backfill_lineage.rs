// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Lineage of the head appointment backfill on a populated database: applied by the migrate
//! role to the schema just before it, it seeds one open PRIMARY row per legacy head, dated
//! from the legacy start, in that head's own tenant. Malformed ids, dissolved departments
//! and closed or voided workplaces seed nothing.
//!
//! Must not use `#[sqlx::test(migrator = ...)]`: that would run the backfill over an empty
//! database before anything is seeded.

mod head_appointments_seed;

use head_appointments_seed::*;
use serde_json::json;
use sqlx::{Connection, PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

const BACKFILL: &str =
    include_str!("../migrations/20261209090001000_org_unit_head_appointments_backfill.sql");
/// The table's own migration, the one before the backfill.
const BEFORE: i64 = 20261209090000000;

/// The deployed, non-superuser migrate role owns the schema it migrates.
async fn as_migrate_role(conn: &mut PgConnection) {
    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "ALTER DATABASE \"{}\" OWNER TO console_app",
        database.replace('"', "\"\"")
    )))
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::query("GRANT CREATE ON SCHEMA public TO console_app")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("SET SESSION AUTHORIZATION console_app")
        .execute(&mut *conn)
        .await
        .unwrap();
}

async fn apply(conn: &mut PgConnection) {
    let mut tx = conn.begin().await.unwrap();
    sqlx::raw_sql(BACKFILL)
        .execute(&mut *tx)
        .await
        .expect("the backfill applies as the migrate role");
    tx.commit().await.unwrap();
}

fn head(emp: Uuid, since: Option<&str>) -> serde_json::Value {
    let mut attrs =
        json!({ "name": "Ops", "kind": "department", "head_employee_id": emp.to_string() });
    if let Some(since) = since {
        attrs["head_since"] = json!(since);
    }
    attrs
}

async fn created_on(pool: &PgPool, workplace: Uuid) -> Date {
    sqlx::query_scalar(
        "SELECT (created_at AT TIME ZONE 'Asia/Seoul')::date FROM workplaces WHERE id = $1",
    )
    .bind(workplace)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn the_backfill_seeds_one_primary_per_legacy_head_in_its_own_tenant(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap().detach();
    as_migrate_role(&mut conn).await;
    sqlx::migrate!("./migrations")
        .run_to(BEFORE, &mut conn)
        .await
        .expect("every migration before the backfill applies");

    let a = tenant(&pool, "lineage-a").await;
    let [a0, a1, _] = a.people;
    let named = unit(&pool, &a, &[head(a0, Some("2026-03-01"))]).await;
    let malformed = unit(
        &pool,
        &a,
        &[json!({ "name": "Ops", "head_employee_id": "not-a-uuid" })],
    )
    .await;
    let mut dissolved_attrs = head(a0, None);
    dissolved_attrs["status"] = json!("dissolved");
    let dissolved = unit(&pool, &a, &[dissolved_attrs]).await;
    let mut moved_attrs = head(a1, None);
    moved_attrs["effective_from"] = json!("2026-05-01");
    let moved = unit(&pool, &a, &[head(a0, Some("2026-01-01")), moved_attrs]).await;
    let open = workplace(&pool, &a, Some(a0), Some(date("2026-04-01")), None, false).await;
    let undated = workplace(&pool, &a, Some(a1), None, None, false).await;
    let closed = workplace(&pool, &a, Some(a0), None, Some(date("2026-02-01")), false).await;
    let voided = workplace(&pool, &a, Some(a0), None, None, true).await;

    let b = tenant(&pool, "lineage-b").await;
    let [b0, b1, _] = b.people;
    let b_named = unit(&pool, &b, &[head(b0, Some("2026-06-01"))]).await;
    let b_open = workplace(&pool, &b, Some(b1), Some(date("2026-07-01")), None, false).await;

    apply(&mut conn).await;

    let primary = |emp: Uuid, from: Date| vec![(emp, "PRIMARY".to_owned(), from, None, None)];
    assert_eq!(rows(&pool, named).await, primary(a0, date("2026-03-01")));
    assert_eq!(
        rows(&pool, moved).await,
        primary(a1, date("2026-05-01")),
        "the newest revision names the head"
    );
    assert_eq!(rows(&pool, open).await, primary(a0, date("2026-04-01")));
    assert_eq!(
        rows(&pool, undated).await,
        primary(a1, created_on(&pool, undated).await)
    );
    for nothing in [malformed, dissolved, closed, voided] {
        assert!(rows(&pool, nothing).await.is_empty());
    }
    assert_eq!(rows(&pool, b_named).await, primary(b0, date("2026-06-01")));
    assert_eq!(rows(&pool, b_open).await, primary(b1, date("2026-07-01")));

    // Each row carries its own tenant, and a department row the revision's author.
    assert_eq!(crossed_tenants(&pool).await, 0);
    let per_tenant: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT org_id, count(*) FROM org_unit_head_appointments GROUP BY org_id ORDER BY org_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut expected = vec![(a.org, 4), (b.org, 2)];
    expected.sort();
    assert_eq!(per_tenant, expected);
    let author: Option<Uuid> = sqlx::query_scalar(
        "SELECT created_by FROM org_unit_head_appointments WHERE target_id = $1",
    )
    .bind(named)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(author, Some(a.actor));

    // A second application adds nothing.
    let before = table(&pool).await;
    apply(&mut conn).await;
    assert_eq!(table(&pool).await, before);
    conn.close().await.unwrap();
}
