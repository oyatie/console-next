// SPDX-License-Identifier: LicenseRef-Proprietary
//! An upgrade beside a release in use, whose requests hold tables that a migration needs.
use std::borrow::Cow;

use sqlx::migrate::{Migrate, Migration, MigrationType};
use sqlx::{Connection, PgConnection, PgPool};

use super::{LOCK_WAITS, apply, install_migrator};

const IN_TRANSACTION: bool = false;
const WITHOUT_TRANSACTION: bool = true;

fn migration(version: i64, sql: &'static str, no_tx: bool) -> Migration {
    Migration::new(
        version,
        Cow::Borrowed("m"),
        MigrationType::Simple,
        sqlx::SqlStr::from_static(sql),
        no_tx,
    )
}

/// Three tables, then two migrations that each need one of them after they have done something else.
fn upgrade() -> Vec<Migration> {
    let of = |version, sql| migration(version, sql, IN_TRANSACTION);
    vec![
        of(
            1,
            "CREATE TABLE free (id int); CREATE TABLE first (id int); CREATE TABLE second (id int)",
        ),
        of(
            2,
            "SET LOCAL lock_timeout = '100ms'; ALTER TABLE free ADD a int; ALTER TABLE first ADD a int",
        ),
        of(
            3,
            "SET LOCAL lock_timeout = '100ms'; ALTER TABLE free ADD b int; ALTER TABLE second ADD a int",
        ),
    ]
}

/// The database as an earlier release left it, on the connection that upgrades it.
async fn installed(pool: &PgPool) -> PgConnection {
    let mut owner = pool.acquire().await.unwrap().detach();
    install_migrator(upgrade()[..1].to_vec())
        .run(&mut owner)
        .await
        .unwrap();
    owner
}

/// A request of the release in use that has read or written `table` and is not done yet.
async fn request(pool: &PgPool, sql: &'static str) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut request = pool.begin().await.unwrap();
    sqlx::query(sql).execute(&mut *request).await.unwrap();
    request
}

async fn ledger(owner: &mut PgConnection) -> Vec<i64> {
    sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success ORDER BY version")
        .fetch_all(owner)
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_table_in_use_delays_the_upgrade_and_stops_nobody_else(pool: PgPool) {
    let mut owner = installed(&pool).await;
    Migrate::lock(&mut owner).await.unwrap();
    let mut blocking = Some(request(&pool, "SELECT FROM first").await);
    let mut waits = 0;
    apply(&install_migrator(upgrade()), &mut owner, async || {
        waits += 1;
        let mut other = pool.acquire().await.unwrap().detach();
        sqlx::raw_sql("SET lock_timeout = '100ms'; INSERT INTO free (id) VALUES (1)")
            .execute(&mut other)
            .await
            .expect("the tables of a migration that was taken back are free during the wait");
        assert!(
            Migrate::lock(&mut other).await.is_err(),
            "no second install starts during the wait"
        );
        other.close().await.unwrap();
        blocking.take().unwrap().rollback().await.unwrap();
    })
    .await
    .unwrap();
    assert_eq!((waits, ledger(&mut owner).await), (1, vec![1, 2, 3]));
}

/// The waits are counted over the whole install, and a later try finds everything before the
/// migration that failed.
#[sqlx::test(migrations = false)]
async fn a_table_that_stays_in_use_ends_the_upgrade_before_its_migration(pool: PgPool) {
    let mut owner = installed(&pool).await;
    let mut first = Some(request(&pool, "SELECT FROM first").await);
    let second = request(&pool, "SELECT FROM second").await;
    let mut waits = 0;
    let error = apply(&install_migrator(upgrade()), &mut owner, async || {
        waits += 1;
        if waits == 4 {
            first.take().unwrap().rollback().await.unwrap();
        }
    })
    .await
    .unwrap_err()
    .to_string();
    assert_eq!((waits, ledger(&mut owner).await), (LOCK_WAITS, vec![1, 2]));
    // The host reads the version out of these words.
    let host_reads = "while executing migration 3: error returned from database: ";
    let says = "in use after 10 waits, and nothing of migration 3 was applied";
    assert!(
        error.contains(host_reads) && error.contains(says),
        "{error}"
    );
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns WHERE table_name = 'free' ORDER BY ordinal_position",
    )
    .fetch_all(&mut owner)
    .await
    .unwrap();
    assert_eq!(columns, ["id", "a"]);

    second.rollback().await.unwrap();
    apply(&install_migrator(upgrade()), &mut owner, async || {
        panic!("nothing is in use")
    })
    .await
    .unwrap();
    assert_eq!(ledger(&mut owner).await, [1, 2, 3]);
}

/// A request that takes the tables in the other order. Postgres ends a deadlock by refusing whoever
/// looks for one first, and that is a migration that waited first.
#[sqlx::test(migrations = false)]
async fn a_deadlock_with_a_request_delays_the_upgrade(pool: PgPool) {
    let mut owner = installed(&pool).await;
    sqlx::raw_sql(
        "CREATE FUNCTION locks(of_table regclass) RETURNS SETOF pg_locks LANGUAGE sql AS $$
             SELECT * FROM pg_locks WHERE relation = of_table AND pid <> pg_backend_pid()
                AND database = (SELECT oid FROM pg_database WHERE datname = current_database()) $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    // Asks for the second table once the request waits for the first, or is done.
    let both = "SET LOCAL deadlock_timeout = '10ms'; ALTER TABLE first ADD a int;
        DO $$ BEGIN
            WHILE EXISTS (SELECT FROM locks('second'))
              AND NOT EXISTS (SELECT FROM locks('first') WHERE NOT granted)
            LOOP PERFORM pg_sleep(0.01); END LOOP;
        END $$;
        ALTER TABLE second ADD a int";
    let mut other = request(&pool, "SELECT FROM second").await;
    let other = async {
        sqlx::raw_sql(
            "SET LOCAL deadlock_timeout = '1min';
             DO $$ BEGIN
                 WHILE NOT EXISTS (SELECT FROM locks('first')) LOOP PERFORM pg_sleep(0.01); END LOOP;
             END $$;
             SELECT FROM first",
        )
        .execute(&mut *other)
        .await
        .expect("the request is served");
        other.commit().await.unwrap();
    };
    let install = install_migrator(vec![
        upgrade().remove(0),
        migration(2, both, IN_TRANSACTION),
    ]);
    let mut waits = 0;
    let (upgraded, ()) = tokio::join!(apply(&install, &mut owner, async || waits += 1), other);
    upgraded.unwrap();
    assert_eq!((waits, ledger(&mut owner).await), (1, vec![1, 2]));
}

/// Built without a transaction, an index stays behind INVALID, and a second try would refuse its name.
#[sqlx::test(migrations = false)]
async fn an_index_that_was_refused_a_lock_is_left_to_a_person(pool: PgPool) {
    let mut owner = installed(&pool).await;
    let _blocking = request(&pool, "INSERT INTO first (id) VALUES (1)").await;
    sqlx::query("SET lock_timeout = '100ms'")
        .execute(&mut owner)
        .await
        .unwrap();
    let index = "CREATE INDEX CONCURRENTLY first_id ON first (id)";
    let index = vec![
        upgrade().remove(0),
        migration(4, index, WITHOUT_TRANSACTION),
    ];
    let error = apply(&install_migrator(index), &mut owner, async || {
        panic!("not tried again")
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("lock timeout"), "{error}");
    let is_valid: bool = sqlx::query_scalar(
        "SELECT indisvalid FROM pg_index WHERE indexrelid = 'first_id'::regclass",
    )
    .fetch_one(&mut owner)
    .await
    .unwrap();
    assert_eq!((is_valid, ledger(&mut owner).await), (false, vec![1]));
}

#[sqlx::test(migrations = false)]
async fn any_other_failure_ends_the_upgrade_at_once(pool: PgPool) {
    let mut owner = installed(&pool).await;
    // A conflict with another transaction, a statement that ran too long, and a wrong migration.
    for sql in [
        "DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '40001'; END $$",
        "SET LOCAL statement_timeout = '50ms'; SELECT pg_sleep(5)",
        "SELECT 1 / 0",
    ] {
        let wrong = vec![upgrade().remove(0), migration(2, sql, IN_TRANSACTION)];
        apply(&install_migrator(wrong), &mut owner, async || {
            panic!("not tried again: {sql}")
        })
        .await
        .unwrap_err();
        assert_eq!(ledger(&mut owner).await, [1]);
    }
}
