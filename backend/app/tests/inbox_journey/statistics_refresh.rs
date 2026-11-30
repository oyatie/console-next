// SPDX-License-Identifier: LicenseRef-Proprietary
//! A create refreshes the employee tables' planner statistics on autovacuum's own rule.

use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_create_refreshes_employee_statistics_only_once_autovacuum_would(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, user, &["SUPER_ADMIN"], None).await;
    let (_, _, branch, unit) = http::structure(&ctx).await;
    sqlx::raw_sql("ALTER TABLE employees SET (autovacuum_enabled = false); ANALYZE employees")
        .execute(&pool)
        .await
        .unwrap();
    let analyzed = || async {
        sqlx::query_scalar::<_, Option<time::OffsetDateTime>>(
            "SELECT last_analyze FROM pg_stat_user_tables WHERE relid = 'employees'::regclass",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = analyzed().await;
    assert!(before.is_some());
    let create = |number: &str| {
        ctx.call(
            "POST",
            "/api/v1/employees",
            Some(http::employee_body(number, &branch, &unit)),
        )
    };
    assert_eq!(create("STATS-1").await.0, StatusCode::CREATED);
    assert_eq!(
        analyzed().await,
        before,
        "one create is below autovacuum's analyze threshold"
    );
    // More rows than the threshold, with this session's counts flushed before the next create reads them.
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("INSERT INTO employees (org_id,company,name,source_filename,source_sheet,source_row,source_key,employment_status,hire_date) \
         SELECT $1,'Synthetic Co','Stats '||g,'inbox.csv','people',g,'stats-'||g,'ACTIVE','2026-01-02' FROM generate_series(1,60) g")
        .bind(org).execute(conn.as_mut()).await.unwrap();
    sqlx::query("SELECT pg_stat_force_next_flush()")
        .execute(conn.as_mut())
        .await
        .unwrap();
    drop(conn);
    assert_eq!(create("STATS-2").await.0, StatusCode::CREATED);
    assert!(
        analyzed().await > before,
        "a create past the threshold refreshes statistics"
    );
}
