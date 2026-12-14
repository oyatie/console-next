// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The pending head appointment reconcile, run after every shipped migration over drift an
//! older pod leaves (a head set, cleared or closed through the legacy columns alone): each
//! legacy head gets its PRIMARY row, rows the legacy columns no longer name end, scheduled
//! successors stay, and nothing crosses tenants. It runs as the runtime role, which is
//! subject to forced RLS, and again as an owner that bypasses it: neither rerun changes a row.

mod head_appointments_seed;

use head_appointments_seed::*;
use serde_json::json;
use sqlx::{Connection, PgPool};
use time::Duration;
use uuid::Uuid;

const RECONCILE: &str =
    include_str!("../pending/20261209090001000_org_unit_head_appointments_reconcile.contract.sql");

async fn reconcile(pool: &PgPool, role: Option<&str>) {
    let mut conn = pool.acquire().await.unwrap().detach();
    if let Some(role) = role {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "SET SESSION AUTHORIZATION {role}"
        )))
        .execute(&mut conn)
        .await
        .unwrap();
    }
    let mut tx = conn.begin().await.unwrap();
    sqlx::raw_sql(RECONCILE)
        .execute(&mut *tx)
        .await
        .expect("the reconcile applies");
    tx.commit().await.unwrap();
    conn.close().await.unwrap();
}

fn names(emp: Option<Uuid>, since: Option<&str>) -> serde_json::Value {
    let mut attrs = json!({ "name": "Ops", "kind": "department" });
    if let Some(emp) = emp {
        attrs["head_employee_id"] = json!(emp.to_string());
    }
    if let Some(since) = since {
        attrs["head_since"] = json!(since);
    }
    attrs
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_reconcile_aligns_appointments_with_the_legacy_heads(pool: PgPool) {
    let t = today(&pool).await;
    let d = Duration::days;
    let jan = date("2026-01-01");

    let a = tenant(&pool, "reconcile-a").await;
    let [a0, a1, a2] = a.people;
    // An older pod moved the department head to a1 from November.
    let moved = unit(&pool, &a, &[names(Some(a1), Some("2026-11-01"))]).await;
    appointment(
        &pool,
        &a,
        ("ORG_UNIT", moved),
        a0,
        "PRIMARY",
        jan,
        None,
        None,
    )
    .await;
    // ...cleared another department's head.
    let cleared = unit(&pool, &a, &[names(None, None)]).await;
    appointment(
        &pool,
        &a,
        ("ORG_UNIT", cleared),
        a0,
        "PRIMARY",
        jan,
        None,
        None,
    )
    .await;
    // A department in step, and one whose head hands over to a scheduled successor.
    let agrees = unit(&pool, &a, &[names(Some(a0), Some("2026-01-01"))]).await;
    appointment(
        &pool,
        &a,
        ("ORG_UNIT", agrees),
        a0,
        "PRIMARY",
        jan,
        None,
        None,
    )
    .await;
    let scheduled = unit(&pool, &a, &[names(Some(a0), Some("2026-01-01"))]).await;
    let next = appointment(
        &pool,
        &a,
        ("ORG_UNIT", scheduled),
        a1,
        "PRIMARY",
        t + d(30),
        None,
        None,
    )
    .await;
    appointment(
        &pool,
        &a,
        ("ORG_UNIT", scheduled),
        a0,
        "PRIMARY",
        jan,
        Some(t + d(29)),
        Some(next),
    )
    .await;
    // Written through the appointment screen, which moves the legacy head only for today:
    // a successor whose start has passed...
    let passed = unit(&pool, &a, &[names(Some(a0), Some("2026-01-01"))]).await;
    let successor = appointment(
        &pool,
        &a,
        ("ORG_UNIT", passed),
        a1,
        "PRIMARY",
        t - d(2),
        None,
        None,
    )
    .await;
    appointment(
        &pool,
        &a,
        ("ORG_UNIT", passed),
        a0,
        "PRIMARY",
        jan,
        Some(t - d(3)),
        Some(successor),
    )
    .await;
    // ...and a head whose end date has passed.
    let ended_early = unit(&pool, &a, &[names(Some(a0), Some("2026-01-01"))]).await;
    appointment(
        &pool,
        &a,
        ("ORG_UNIT", ended_early),
        a0,
        "PRIMARY",
        jan,
        Some(t - d(2)),
        None,
    )
    .await;
    // A workplace head set through the legacy column only.
    let set = workplace(&pool, &a, Some(a2), Some(date("2026-10-01")), None, false).await;
    // A workplace an older pod closed, with a head and a co-head still open.
    let closed = workplace(&pool, &a, None, None, Some(date("2026-11-15")), false).await;
    appointment(
        &pool,
        &a,
        ("WORKPLACE", closed),
        a0,
        "PRIMARY",
        jan,
        None,
        None,
    )
    .await;
    appointment(
        &pool,
        &a,
        ("WORKPLACE", closed),
        a1,
        "CO_HEAD",
        jan,
        None,
        None,
    )
    .await;

    let b = tenant(&pool, "reconcile-b").await;
    let [b0, b1, _] = b.people;
    let b_set = workplace(&pool, &b, Some(b0), Some(date("2026-09-01")), None, false).await;
    appointment(
        &pool,
        &b,
        ("WORKPLACE", b_set),
        b1,
        "PRIMARY",
        jan,
        None,
        None,
    )
    .await;

    // The runtime role: forced RLS, so only the per-tenant loop sees each tenant's rows.
    reconcile(&pool, Some("console_rt")).await;

    let row = |emp, role: &str, from, to, by| (emp, role.to_owned(), from, to, by);
    let moved_rows = rows(&pool, moved).await;
    assert_eq!(
        moved_rows[0],
        row(a0, "PRIMARY", jan, Some(date("2026-10-31")), None)
    );
    assert_eq!(
        moved_rows[1],
        row(a1, "PRIMARY", date("2026-11-01"), None, None)
    );
    assert_eq!(moved_rows.len(), 2);
    assert_eq!(
        rows(&pool, cleared).await,
        vec![row(a0, "PRIMARY", jan, Some(t - d(1)), None)]
    );
    assert_eq!(
        rows(&pool, agrees).await,
        vec![row(a0, "PRIMARY", jan, None, None)]
    );
    assert_eq!(
        rows(&pool, scheduled).await,
        vec![
            row(a0, "PRIMARY", jan, Some(t + d(29)), Some(next)),
            row(a1, "PRIMARY", t + d(30), None, None),
        ],
        "a scheduled successor and its predecessor stay"
    );
    assert_eq!(
        rows(&pool, passed).await,
        vec![
            row(a0, "PRIMARY", jan, Some(t - d(3)), Some(successor)),
            row(a1, "PRIMARY", t - d(2), None, None),
        ],
        "the screen's successor keeps the unit"
    );
    assert_eq!(
        rows(&pool, ended_early).await,
        vec![row(a0, "PRIMARY", jan, Some(t - d(2)), None)],
        "an ended head stays ended"
    );
    assert_eq!(
        rows(&pool, set).await,
        vec![row(a2, "PRIMARY", date("2026-10-01"), None, None)]
    );
    let ended = Some(date("2026-11-14"));
    assert_eq!(
        rows(&pool, closed).await,
        vec![
            row(a0, "PRIMARY", jan, ended, None),
            row(a1, "CO_HEAD", jan, ended, None)
        ]
    );
    assert_eq!(
        rows(&pool, b_set).await,
        vec![
            row(b1, "PRIMARY", jan, Some(date("2026-08-31")), None),
            row(b0, "PRIMARY", date("2026-09-01"), None, None),
        ]
    );
    assert_eq!(crossed_tenants(&pool).await, 0);

    // Idempotent, under forced RLS and for an owner that bypasses it.
    let after = table(&pool).await;
    reconcile(&pool, Some("console_rt")).await;
    assert_eq!(table(&pool).await, after);
    reconcile(&pool, None).await;
    assert_eq!(table(&pool).await, after);
}
