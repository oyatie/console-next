// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The default settings an audit row names are stored once, unchangeably, and nobody waits for them.
use serde_json::{Value, json};
use sqlx::PgPool;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

fn defaults(kind: char) -> Value {
    json!({"payroll.pay_day": format!("sha256:{}", String::from(kind).repeat(64))})
}

async fn named<'e>(by: impl sqlx::PgExecutor<'e>, versions: &Value) -> Option<Vec<u8>> {
    sqlx::query_scalar("SELECT audit_setting_set($1)")
        .bind(versions)
        .fetch_one(by)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_set_is_stored_once_and_never_changes(pool: PgPool) {
    let set = named(&pool, &defaults('a')).await.unwrap();
    assert_eq!(named(&pool, &defaults('a')).await.unwrap(), set);
    let stored: Vec<Value> = sqlx::query_scalar("SELECT versions FROM audit_setting_sets")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(stored, [defaults('a')]);
    for (change, refusal) in [
        ("UPDATE audit_setting_sets SET versions = '{}'", "append-only"),
        ("DELETE FROM audit_setting_sets", "append-only"),
        ("TRUNCATE audit_setting_sets", "append-only"),
        ("INSERT INTO audit_setting_sets VALUES ('\\x00', '{}')", "own_checksum"),
        ("SELECT audit_setting_set('{\"payroll.pay_day\": \"25\"}')", "versions_only"),
        ("SELECT audit_setting_set('{\"payroll.pay_day\": 25}')", "versions_only"),
        ("SELECT audit_setting_set(jsonb_build_object('Morgan Lee 010-0000-0000', 'sha256:' || repeat('a', 64)))", "versions_only"),
        ("INSERT INTO audit_events (action, target_type, target_id, trace_id, span_id, occurred_at, setting_set)
          VALUES ('test.act', 'test', '1', repeat('a', 32), repeat('b', 16), now(), '\\x00')", "does not exist: setting_set"),
    ] {
        let error = sqlx::query(change).execute(&pool).await.unwrap_err();
        assert!(error.to_string().contains(refusal), "{change}: {error}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_row_never_waits_for_another_to_store_its_set(pool: PgPool) {
    let mut first = pool.begin().await.unwrap();
    let set = named(&mut *first, &defaults('a')).await.unwrap();
    let mut second = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '1s'")
        .execute(&mut *second)
        .await
        .unwrap();
    assert_eq!(named(&mut *second, &defaults('a')).await, None);
    first.commit().await.unwrap();
    assert_eq!(named(&mut *second, &defaults('a')).await, Some(set.clone()));
    second.commit().await.unwrap();

    // A set of a transaction that was undone is stored by the next one.
    let mut undone = pool.begin().await.unwrap();
    named(&mut *undone, &defaults('b')).await.unwrap();
    undone.rollback().await.unwrap();
    for mode in ["ISOLATION LEVEL REPEATABLE READ", "READ ONLY"] {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("SET TRANSACTION {mode}")))
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(
            named(&mut *tx, &defaults('a')).await,
            Some(set.clone()),
            "{mode}"
        );
        assert_eq!(named(&mut *tx, &defaults('b')).await, None, "{mode}");
    }
    assert!(named(&pool, &defaults('b')).await.is_some());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn only_the_functions_reach_the_sets(pool: PgPool) {
    let (table, read, store): (bool, bool, Vec<String>) = sqlx::query_as(
        "SELECT has_table_privilege('console_rt', 'audit_setting_sets', 'SELECT, INSERT, UPDATE, DELETE, TRUNCATE'),
                has_function_privilege('console_rt', 'audit_decision(bytea, jsonb)', 'EXECUTE'),
                ARRAY(SELECT login FROM unnest(ARRAY['console_leave_cmd', 'console_ontology_cmd', 'console_platform_force_cmd', 'console_rt']) login
                       WHERE has_function_privilege(login, 'audit_setting_set(jsonb)', 'EXECUTE'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!table && read);
    assert_eq!(
        store,
        ["console_leave_cmd", "console_ontology_cmd", "console_rt"]
    );
}
