// SPDX-License-Identifier: LicenseRef-Proprietary
//! A setup registration cancel of any size as a background job: submitted once, worked through in batches that are
//! each one transaction, each person's outcome written beside their change, so a stop, a crash or a replay never
//! cancels anyone twice or leaves a half-written person.

use std::time::Duration;

use console_hr_adapter_postgres::bulk_job::{BulkAct, BulkJobStep, EmployeeBulkJob};
use console_hr_adapter_postgres::registration_void::BulkSetupDeleteRequest;
use console_hr_adapter_postgres::{HrError, HrService};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

use crate::fixture::Fixture;
use crate::registration_hires::hires;
use crate::void::{register, visible};

pub(crate) const ACT: BulkAct = BulkAct::SetupDelete;

pub(crate) fn by_ids(ids: &[Uuid]) -> BulkSetupDeleteRequest {
    serde_json::from_value(json!({ "employee_ids": ids })).unwrap()
}

pub(crate) fn by_filter(expected_count: usize) -> BulkSetupDeleteRequest {
    serde_json::from_value(json!({
        "selection": { "query": {}, "exclude_employee_ids": [], "expected_count": expected_count }
    }))
    .unwrap()
}

pub(crate) async fn submit(
    f: &Fixture,
    key: &str,
    body: BulkSetupDeleteRequest,
) -> Result<(EmployeeBulkJob, bool), HrError> {
    f.hr.submit_setup_delete_job(f.principal.clone(), key.to_owned(), body)
        .await
}

pub(crate) async fn count(pool: &PgPool, sql: &str, job: Uuid) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(job)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// An ended job keeps its counts and outcome, never what it applied (a note about the people) or whom it acted as.
pub(crate) async fn forgotten(pool: &PgPool, job: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT params = '{}'::jsonb AND principal = '{}'::jsonb FROM employee_bulk_jobs WHERE id = $1",
    )
    .bind(job)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The fixture with the submitter's live grant: a job re-reads it before every batch.
pub(crate) async fn fixture(pool: PgPool) -> Fixture {
    let f = crate::fixture::fixture(pool.clone()).await;
    let (org, user) = (
        *f.principal.org_id.as_uuid(),
        *f.principal.user_id.as_uuid(),
    );
    crate::lifecycle_grant::grant_hr_basic(&pool, org, user, &["view", "edit"]).await;
    f
}

/// Every person's `employee.setup_delete` event among the job's people: one per cancelled person, never two.
pub(crate) async fn cancel_events(pool: &PgPool, job: Uuid) -> (i64, i64) {
    sqlx::query_as(
        "SELECT count(*), count(DISTINCT a.target_id) FROM audit_events a \
          WHERE a.action = 'employee.setup_delete' AND a.target_id IN \
            (SELECT employee_id::text FROM employee_bulk_job_items WHERE job_id = $1)",
    )
    .bind(job)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The job, its items and the people agree: as many done items as cancelled people, as many as the job counts.
pub(crate) async fn consistent(pool: &PgPool, f: &Fixture, job: Uuid) -> i32 {
    let read = f.hr.bulk_job(&f.principal, job).await.unwrap();
    let done_items = count(
        pool,
        "SELECT count(*) FROM employee_bulk_job_items WHERE job_id = $1 AND state = 'done'",
        job,
    )
    .await;
    let (events, people) = cancel_events(pool, job).await;
    assert_eq!(i64::from(read.done), done_items, "{read:?}");
    assert_eq!(
        (events, people),
        (done_items, done_items),
        "each cancelled person once"
    );
    read.done
}

/// Drives `act`'s jobs until `job` ends, letting each retry's wait pass at once: a person the server failed on waits
/// before their next try, and the driver stops while only such people are left.
pub(crate) async fn drive_past_waits(f: &Fixture, pool: &PgPool, act: BulkAct, job: Uuid) {
    for _ in 0..10 {
        f.hr.drive_bulk_jobs(f.principal.org_id, act).await;
        let ended: bool = sqlx::query_scalar(
            "SELECT finished_at IS NOT NULL FROM employee_bulk_jobs WHERE id = $1",
        )
        .bind(job)
        .fetch_one(pool)
        .await
        .unwrap();
        if ended {
            return;
        }
        sqlx::query(
            "UPDATE employee_bulk_job_items SET tried_at = tried_at - interval '1 hour' \
              WHERE job_id = $1 AND tried_at IS NOT NULL",
        )
        .bind(job)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// A runtime-role pool under a tight statement and transaction budget: nothing longer than one batch fits.
pub(crate) async fn budgeted(pool: &PgPool) -> PgPool {
    let options = pool.connect_options().as_ref().clone();
    PgPoolOptions::new()
        .max_connections(2)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt")
                    .execute(&mut *conn)
                    .await?;
                sqlx::query("SET statement_timeout = '5s'")
                    .execute(&mut *conn)
                    .await?;
                sqlx::query("SET transaction_timeout = '10s'")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_job_cancels_1029_people_in_batches_that_each_fit_a_ten_second_transaction(pool: PgPool) {
    let base = fixture(pool.clone()).await;
    let people = hires(&base, 1029).await;
    let budget = budgeted(&pool).await;
    let f = Fixture {
        hr: HrService::new(budget.clone()),
        rt: budget,
        ..base
    };
    let (job, created) = submit(&f, "bulk-job-1029-people", by_ids(&people))
        .await
        .unwrap();
    assert!(created);
    assert_eq!(
        (job.state.as_str(), job.total, job.pending),
        ("queued", 1029, 1029)
    );

    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;

    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (
            read.state.as_str(),
            read.done,
            read.refused,
            read.failed,
            read.pending
        ),
        ("done", 1029, 0, 0, 0),
        "{read:?}"
    );
    assert_eq!(consistent(&pool, &f, job.id).await, 1029);
    for id in [people[0], people[514], people[1028]] {
        assert!(!visible(&f, id).await, "{id} is cancelled");
    }
    // Each batch published its progress: the 1,029 went in batches of the act's size, not in one transaction.
    let batches = count(
        &pool,
        "SELECT count(*) FROM audit_events WHERE action = 'employee.bulk_job.progress' AND target_id = ($1::uuid)::text",
        job.id,
    )
    .await;
    assert!(
        batches >= i64::try_from(1029_usize.div_ceil(ACT.batch_size())).unwrap(),
        "{batches} progress events"
    );
    // One batch event with the whole job's counts, as a synchronous request writes one per request.
    let batch: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE action = 'employee.setup_delete.bulk' AND target_id = ($1::uuid)::text",
    )
    .bind(job.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (batch["requested"].as_i64(), batch["done"].as_i64()),
        (Some(1029), Some(1029))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_crash_mid_batch_rolls_back_whole_and_the_resumed_job_cancels_each_person_once(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 150).await;
    let (job, _) = submit(&f, "bulk-job-crash-resume", by_ids(&people))
        .await
        .unwrap();
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, ACT).await.unwrap(),
        BulkJobStep::Progressed
    );
    let first = consistent(&pool, &f, job.id).await;
    assert_eq!(first, i32::try_from(ACT.batch_size()).unwrap());

    // The next batch dies after every person in it was cancelled in its transaction, as the outcomes are written:
    // nothing of it commits, and the committed batch stays.
    for sql in [
        "CREATE FUNCTION test_crash_mid_batch() RETURNS trigger LANGUAGE plpgsql AS \
           $$BEGIN RAISE EXCEPTION 'the process died mid-batch'; END$$",
        "CREATE TRIGGER test_crash_mid_batch BEFORE UPDATE ON employee_bulk_job_items \
           FOR EACH ROW WHEN (NEW.state <> 'pending') EXECUTE FUNCTION test_crash_mid_batch()",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    let crashed = f.hr.bulk_job_step(f.principal.org_id, ACT).await;
    assert!(crashed.is_err(), "{crashed:?}");
    assert_eq!(consistent(&pool, &f, job.id).await, first);
    let (cancelled, _) = cancel_events(&pool, job.id).await;
    assert_eq!(
        cancelled,
        i64::from(first),
        "no one of the crashed batch stays cancelled"
    );
    sqlx::query("DROP TRIGGER test_crash_mid_batch ON employee_bulk_job_items")
        .execute(&pool)
        .await
        .unwrap();

    // The schedule loop finds the job with no heartbeat for a minute and drives it from what committed.
    sqlx::query(
        "UPDATE employee_bulk_jobs SET heartbeat_at = now() - interval '2 minutes' WHERE id = $1",
    )
    .bind(job.id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(f.hr.resume_bulk_jobs().await.unwrap(), 1);
    let read = finished(&f, job.id).await;
    assert_eq!(
        (read.state.as_str(), read.done, read.pending),
        ("done", 150, 0),
        "{read:?}"
    );
    assert_eq!(consistent(&pool, &f, job.id).await, 150);
}

/// Waits for a job a spawned driver runs.
async fn finished(f: &Fixture, id: Uuid) -> EmployeeBulkJob {
    for _ in 0..600 {
        let job = f.hr.bulk_job(&f.principal, id).await.unwrap();
        if job.finished_at.is_some() {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("the job did not finish");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_repeated_submit_answers_the_same_job_and_another_body_under_its_key_is_refused(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let first = register(&f, "bj-idem-1", "2026-09-01", "BJ-001").await;
    let second = register(&f, "bj-idem-2", "2026-09-01", "BJ-002").await;
    let key = "bulk-job-idempotent-submit";
    let (job, created) = submit(&f, key, by_ids(&[first, second, first]))
        .await
        .unwrap();
    assert!(created);
    assert_eq!(job.total, 2, "a repeated id is one person");
    let (again, created) = submit(&f, key, by_ids(&[first, second, first]))
        .await
        .unwrap();
    assert_eq!((again.id, created), (job.id, false));
    let other = submit(&f, key, by_ids(&[first])).await.unwrap_err();
    assert_eq!(
        (other.status.as_u16(), other.code),
        (409, "idempotency_key_reused")
    );
    let (jobs, items): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM employee_bulk_jobs WHERE org_id = $1), \
                (SELECT count(*) FROM employee_bulk_job_items WHERE org_id = $1)",
    )
    .bind(f.principal.org_id.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((jobs, items), (1, 2));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_filter_is_frozen_at_submit_and_bound_to_the_count_the_caller_confirmed(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 5).await;
    let changed = submit(&f, "bulk-job-count-binding-1", by_filter(4))
        .await
        .unwrap_err();
    assert_eq!(
        (changed.status.as_u16(), changed.code),
        (409, "bulk_selection_changed")
    );
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM employee_bulk_jobs WHERE org_id = $1")
        .bind(f.principal.org_id.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(jobs, 0, "nothing was written");

    let (job, _) = submit(&f, "bulk-job-count-binding-2", by_filter(5))
        .await
        .unwrap();
    assert_eq!(job.total, 5);
    // Someone registered after the submit is not in the job: its people were frozen then.
    let late = register(&f, "bj-late", "2026-09-01", "BJ-LATE").await;
    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!((read.state.as_str(), read.done), ("done", 5));
    assert!(visible(&f, late).await);
    assert!(!visible(&f, people[0]).await);
}
