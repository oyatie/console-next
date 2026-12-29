// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever saves beside somebody else's long work is told to try again, because the wait ends before the statement
//! does. A database made before its roles had that limit gives them none: the serving connections bring it along.

use console_platform_db::{lock_close_key, watch_busy};
use sqlx::{AssertSqlSafe, Executor, PgPool, Postgres};
use uuid::Uuid;

use super::plans_per_company_tests::served;
use super::serving::connect_command_pool;
use crate::config::{AppConfig, db_pool::COMMAND_POOL_CONNECTIONS};

/// The limit in milliseconds, and where it comes from.
async fn limit(conn: impl Executor<'_, Database = Postgres>) -> (String, String) {
    sqlx::query_as("SELECT setting, source FROM pg_settings WHERE name = 'lock_timeout'")
        .fetch_one(conn)
        .await
        .unwrap()
}

fn brought() -> (String, String) {
    ("5000".into(), "client".into())
}

#[sqlx::test(migrations = false)]
async fn the_pool_that_serves_requests_brings_the_limit(owner: PgPool) {
    assert_eq!(limit(&served(&owner).await).await, brought());
}

#[sqlx::test(migrations = false)]
async fn a_role_without_a_limit_is_told_that_somebody_is_working(owner: PgPool) {
    let role = format!("console_lock_wait_test_{}", Uuid::new_v4().simple());
    let password = Uuid::new_v4();
    // Both are made here, so nothing from outside reaches this statement.
    let create = format!(
        "CREATE ROLE {role} LOGIN NOINHERIT PASSWORD '{password}'; \
         ALTER ROLE {role} SET statement_timeout = '30s'; \
         ALTER ROLE {role} SET idle_in_transaction_session_timeout = '30s'; \
         ALTER ROLE {role} SET transaction_timeout = '45s'"
    );
    sqlx::raw_sql(AssertSqlSafe(create))
        .execute(&owner)
        .await
        .unwrap();
    let options = owner.connect_options();
    let url = format!(
        "postgres://{role}:{password}@{}:{}/{}",
        options.get_host(),
        options.get_port(),
        options.get_database().unwrap(),
    );
    let plain = PgPool::connect(&url).await.unwrap();
    assert_eq!(limit(&plain).await.0, "0", "the role itself has none");
    plain.close().await;

    let config = AppConfig::from_pairs([("CONSOLE_APP_ROLE", "api")]).unwrap();
    let pool = connect_command_pool(&url, &role, "TEST_DATABASE_URL", &config)
        .await
        .unwrap();
    let mut used = pool.acquire().await.unwrap();
    used.execute("SET lock_timeout = 0").await.unwrap();
    drop(used);
    // All the pool has at once, so that the one that was used is among them.
    let mut all = Vec::new();
    for _ in 0..COMMAND_POOL_CONNECTIONS {
        let mut conn = pool.acquire().await.unwrap();
        assert_eq!(limit(&mut *conn).await, brought());
        all.push(conn);
    }
    drop(all);

    let company = Uuid::new_v4();
    let mut close = owner.begin().await.unwrap();
    lock_close_key(&mut close, company).await.unwrap();
    let mut save = pool.begin().await.unwrap();
    let (waited, busy) = watch_busy(lock_close_key(&mut save, company)).await;
    assert!(waited.is_err());
    assert_eq!(busy, Some("period_busy"));

    save.rollback().await.unwrap();
    pool.close().await;
    sqlx::raw_sql(AssertSqlSafe(format!("DROP ROLE {role}")))
        .execute(&owner)
        .await
        .unwrap();
}
