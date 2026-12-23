// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk registration cancel job meets trouble: a person the server fails on now and then, an import holding the
//! tenant, and steps that fail before they reach anyone.

use console_hr_adapter_postgres::bulk_job::BulkJobStep;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job::{ACT, by_ids, cancel_events, fixture, submit};
use crate::registration_hires::hires;
use crate::void::visible;

/// Every write of `flaky`'s row fails until the sequence has passed `times`, and every write of `broken`'s row fails:
/// a server failure on one person, which the batch's savepoint keeps to that person.
async fn failing(pool: &PgPool, flaky: Uuid, times: i64, broken: Uuid) {
    for sql in [
        "CREATE SEQUENCE bulk_job_flaky".to_owned(),
        format!(
            "CREATE FUNCTION bulk_job_flaky() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN \
               IF OLD.id = '{flaky}' AND nextval('bulk_job_flaky') <= {times} THEN \
                 RAISE EXCEPTION 'synthetic transient failure'; END IF; \
               IF OLD.id = '{broken}' THEN RAISE EXCEPTION 'synthetic lasting failure'; END IF; \
               RETURN NEW; END $$"
        ),
        "CREATE TRIGGER bulk_job_flaky BEFORE UPDATE ON employees FOR EACH ROW \
           EXECUTE FUNCTION bulk_job_flaky()"
            .to_owned(),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(pool)
            .await
            .unwrap();
    }
}

async fn item(pool: &PgPool, job: Uuid, id: Uuid) -> (String, i32, Option<String>) {
    sqlx::query_as(
        "SELECT state, attempts, code FROM employee_bulk_job_items WHERE job_id = $1 AND employee_id = $2",
    )
    .bind(job)
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_the_server_fails_on_is_tried_three_times_before_their_failure_is_final(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 3).await;
    let (flaky, broken, plain) = (people[0], people[1], people[2]);
    failing(&pool, flaky, 2, broken).await;
    let (job, _) = submit(&f, "bulk-job-transient-retry", by_ids(&people))
        .await
        .unwrap();
    crate::bulk_job::drive_past_waits(&f, &pool, ACT, job.id).await;

    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.refused, read.failed),
        ("done", 2, 0, 1),
        "{read:?}"
    );
    // Failed twice, then cancelled on the third try.
    assert_eq!(item(&pool, job.id, flaky).await, ("done".into(), 2, None));
    assert!(!visible(&f, flaky).await);
    // Failed on every try: final after the third, and left as they were.
    let (state, attempts, code) = item(&pool, job.id, broken).await;
    assert_eq!((state.as_str(), attempts), ("failed", 3));
    assert!(code.is_some());
    assert!(visible(&f, broken).await);
    assert_eq!(item(&pool, job.id, plain).await, ("done".into(), 0, None));
    let (events, distinct) = cancel_events(&pool, job.id).await;
    assert_eq!((events, distinct), (2, 2), "each cancelled person once");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_job_an_import_holds_back_waits_and_fails_once_held_for_thirty_minutes(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let org = *f.principal.org_id.as_uuid();
    let people = hires(&f, 2).await;
    let (job, _) = submit(&f, "bulk-job-import-wait", by_ids(&people))
        .await
        .unwrap();
    // An import's apply holds the tenant's recording lock for its whole transaction.
    let mut apply = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{org}"))
        .execute(apply.as_mut())
        .await
        .unwrap();
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, ACT).await.unwrap(),
        BulkJobStep::Waiting
    );
    let waiting = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!((waiting.state.as_str(), waiting.done), ("running", 0));

    // Thirty minutes on, still held: the job ends with a reason, and nobody was touched.
    sqlx::query(
        "UPDATE employee_bulk_jobs SET heartbeat_at = now() - interval '31 minutes' WHERE id = $1",
    )
    .bind(job.id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, ACT).await.unwrap(),
        BulkJobStep::Progressed
    );
    apply.rollback().await.unwrap();
    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.pending),
        ("failed", 2),
        "{read:?}"
    );
    assert_eq!(read.error.unwrap()["code"], "bulk_job_wait_expired");
    for id in people {
        assert!(visible(&f, id).await);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn steps_that_fail_before_claiming_a_job_count_against_the_oldest_open_one(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 2).await;
    let (job, _) = submit(&f, "bulk-job-unclaimed-failures", by_ids(&people))
        .await
        .unwrap();
    for _ in 0..3 {
        f.hr.count_failed_step(f.principal.org_id, ACT, None)
            .await
            .unwrap();
    }
    let ended: (String, Value) =
        sqlx::query_as("SELECT state, error FROM employee_bulk_jobs WHERE id = $1")
            .bind(job.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ended.0, "failed");
    assert_eq!(ended.1["code"], "bulk_job_batch_failed");
}
