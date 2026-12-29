// SPDX-License-Identifier: LicenseRef-Proprietary
//! A plan is made for the company that asks first: the row rules read the company from the session, and
//! the estimates follow it. Kept on a pooled connection, it would read a company of thousands the way
//! that suits one of three. So nothing planned for one request may serve the next, however it ended.

use std::time::Duration;

use sqlx::{AssertSqlSafe, PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::runtime_pool::connect_runtime_pool;
use crate::config::AppConfig;

/// The pool the API serves requests from, logged in as its own role.
pub(super) async fn served(owner: &PgPool) -> PgPool {
    let options = owner.connect_options();
    let url = format!(
        "postgres://console_rt:{}@{}:{}/{}",
        std::env::var("CONSOLE_TEST_RUNTIME_PASSWORD").unwrap(),
        options.get_host(),
        options.get_port(),
        options.get_database().unwrap(),
    );
    let config = AppConfig::from_pairs([("CONSOLE_APP_ROLE", "api")]).unwrap();
    connect_runtime_pool(&url, &config).await.unwrap()
}

async fn company(owner: &PgPool, people: i32) -> sqlx::Result<Uuid> {
    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Company')")
        .bind(company)
        .bind(format!("company-{people}"))
        .execute(owner)
        .await?;
    sqlx::query(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key) \
         SELECT $1, 'Company', 'Person', 'console', 'people', n, n::text FROM generate_series(1, $2) n",
    )
    .bind(company)
    .bind(people)
    .execute(owner)
    .await?;
    Ok(company)
}

/// Reads a company's people and says for how many the statement was planned.
async fn planned_for(conn: &mut PgConnection, company: Uuid) -> sqlx::Result<f64> {
    const PEOPLE: &str = "SELECT id FROM employees";
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(company.to_string())
        .execute(&mut *conn)
        .await?;
    sqlx::query(PEOPLE).fetch_all(&mut *conn).await?;
    // The very statement that was just read, by the name the connection knows it under.
    let name: String =
        sqlx::query_scalar("SELECT name FROM pg_prepared_statements WHERE statement = $1")
            .bind(PEOPLE)
            .fetch_one(&mut *conn)
            .await?;
    let plan: serde_json::Value = sqlx::query_scalar(AssertSqlSafe(format!(
        "EXPLAIN (FORMAT JSON) EXECUTE {name}"
    )))
    .fetch_one(conn)
    .await?;
    Ok(plan[0]["Plan"]["Plan Rows"].as_f64().unwrap())
}

async fn backend_pid(conn: &mut PgConnection) -> sqlx::Result<i32> {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
}

/// The connection `pid` once it is back in the pool. Another one would have no plans to show.
async fn again(pool: &PgPool, pid: i32) -> sqlx::Result<Transaction<'static, Postgres>> {
    for _ in 0..500 {
        let mut tx = pool.begin().await?;
        if backend_pid(&mut tx).await? == pid {
            return Ok(tx);
        }
        drop(tx);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the pool did not keep the connection")
}

/// How a request may end while it holds its connection.
#[derive(Clone, Copy, Debug)]
enum End {
    Commit,
    Rollback,
    /// The handler returns early, or its client goes away between two statements.
    Dropped,
    /// A statement fails and leaves the transaction aborted.
    Failed,
    /// The request's time runs out while a statement is running.
    CutOff,
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_next_company_gets_its_own_plan_however_a_request_ends(
    owner: PgPool,
) -> sqlx::Result<()> {
    const PEOPLE: i32 = 3_000;
    let (small, large) = (company(&owner, 3).await?, company(&owner, PEOPLE).await?);
    sqlx::raw_sql("ANALYZE employees").execute(&owner).await?;
    let pool = served(&owner).await;
    for end in [
        End::Commit,
        End::Rollback,
        End::Dropped,
        End::Failed,
        End::CutOff,
    ] {
        let mut tx = pool.begin().await?;
        let first = backend_pid(&mut tx).await?;
        let rows = planned_for(&mut tx, small).await?;
        assert!(
            rows < 100.0,
            "{end:?}: planned for {rows} people, there are 3"
        );
        match end {
            End::Commit => tx.commit().await?,
            End::Rollback => tx.rollback().await?,
            End::Dropped => drop(tx),
            End::Failed => {
                assert!(sqlx::query("SELECT 1/0").execute(&mut *tx).await.is_err());
                drop(tx);
            }
            End::CutOff => {
                let slow = sqlx::query("SELECT pg_sleep(0.5)");
                let limit = Duration::from_millis(100);
                assert!(
                    tokio::time::timeout(limit, slow.execute(&mut *tx))
                        .await
                        .is_err()
                );
                drop(tx);
            }
        }
        let mut tx = again(&pool, first).await?;
        let rows = planned_for(&mut tx, large).await?;
        assert!(
            (f64::from(PEOPLE) / 2.0..f64::from(PEOPLE) * 2.0).contains(&rows),
            "{end:?}: planned for {rows} people, there are {PEOPLE}"
        );
        tx.commit().await?;
    }
    Ok(())
}
