// SPDX-License-Identifier: LicenseRef-Proprietary
//! The apply job's one transaction is not a request: it is not bound by the serving role's
//! transaction cap. Synthetic data.
use std::time::Duration;

use sqlx::PgPool;

use crate::harness::importer;
use crate::mig_job::{body, staged};

/// Postgres keeps a running transaction's timer when the cap is raised inside it; turning the
/// cap off and on again starts a new timer from that moment. The session cap stands in for the
/// serving role's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_cap_lifted_inside_a_running_transaction_lets_it_outlast_the_session_cap(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("SET transaction_timeout = '1s'")
        .execute(&mut *conn)
        .await
        .unwrap();
    let mut tx = sqlx::Connection::begin(&mut *conn).await.unwrap();
    sqlx::raw_sql("SET LOCAL transaction_timeout = 0; SET LOCAL transaction_timeout = '10min'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SELECT pg_sleep(1.5)")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Raised alone, the cap keeps the timer started at the transaction's start.
    let mut tx = sqlx::Connection::begin(&mut *conn).await.unwrap();
    sqlx::query("SET LOCAL transaction_timeout = '10min'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let late = sqlx::query("SELECT pg_sleep(1.5)").execute(&mut *tx).await;
    assert!(
        late.is_err(),
        "a raised cap alone outlasted the session cap"
    );
    drop(tx);
    tokio::time::sleep(Duration::from_millis(50)).await;
}

/// Notes the caps that every write to the people from here on runs under.
pub(crate) async fn note_caps(owner: &PgPool) {
    sqlx::raw_sql(
        "CREATE TABLE seen_cap(v text); GRANT INSERT ON seen_cap TO PUBLIC;
         CREATE FUNCTION note_cap() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           INSERT INTO public.seen_cap
             VALUES (concat_ws('/', current_setting('transaction_timeout'), current_setting('statement_timeout'),
                               current_setting('lock_timeout')));
           RETURN NULL;
         END $$;
         CREATE TRIGGER note_cap AFTER INSERT OR UPDATE OR DELETE ON employees
           FOR EACH STATEMENT EXECUTE FUNCTION note_cap();",
    )
    .execute(owner)
    .await
    .unwrap();
}

pub(crate) async fn seen_caps(owner: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT DISTINCT v FROM seen_cap")
        .fetch_all(owner)
        .await
        .unwrap()
}

/// The apply transaction writes its people under the raised caps, the transaction's and each
/// statement's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_apply_transaction_runs_under_the_raised_cap(pool: PgPool) {
    let i = importer(pool).await;
    let (run, digest) = staged(&i, 3).await;
    let org = i.f.principal.org_id;
    note_caps(&i.owner).await;
    i.f.hr
        .start_apply(i.f.principal.clone(), run, body(&digest))
        .await
        .unwrap();
    i.f.hr
        .drive_apply(Some(i.store.clone()), org, run)
        .await
        .unwrap();
    assert_eq!(seen_caps(&i.owner).await, ["10min/10min/10min"]);
}
