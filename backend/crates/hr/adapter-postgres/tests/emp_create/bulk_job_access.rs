// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk registration cancel job and its submitter's access: read live at submit and before every batch, so access
//! lost mid-job stops the job before the next person.

use console_hr_adapter_postgres::bulk_job::BulkJobStep;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job::{ACT, by_ids, cancel_events, count, fixture, submit};
use crate::registration_hires::hires;
use crate::void::visible;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_to_the_submitters_access_stops_the_job_before_the_next_person(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 3).await;
    let (job, _) = submit(&f, "bulk-job-authority-change", by_ids(&people))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO subject_authz_versions (org_id, user_id, version, session_generation, updated_at) \
         VALUES ($1, $2, 1, 1, now()) ON CONFLICT (org_id, user_id) DO UPDATE \
         SET version = subject_authz_versions.version + 1",
    )
    .bind(f.principal.org_id.as_uuid())
    .bind(f.principal.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.pending),
        ("failed", 0, 3),
        "{read:?}"
    );
    assert_eq!(read.error.unwrap()["code"], "bulk_job_authority_changed");
    for id in people {
        assert!(visible(&f, id).await);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_grant_revoked_mid_job_stops_it_before_the_next_batch(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 150).await;
    let (job, _) = submit(&f, "bulk-job-live-revocation", by_ids(&people))
        .await
        .unwrap();
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, ACT).await.unwrap(),
        BulkJobStep::Progressed
    );
    // The submitter's grant ends, with no version bumped anywhere: the next batch reads the grants as they stand.
    sqlx::query(
        "UPDATE access_grants SET valid_to = now() - interval '1 hour' WHERE account_id = $1",
    )
    .bind(f.principal.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
    let batch = i32::try_from(ACT.batch_size()).unwrap();
    let read: (String, i32, i32, Value) = sqlx::query_as(
        "SELECT state, done, total - done - refused - failed, error FROM employee_bulk_jobs WHERE id = $1",
    )
    .bind(job.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (read.0.as_str(), read.1, read.2),
        ("failed", batch, 150 - batch),
        "{read:?}"
    );
    assert_eq!(read.3["code"], "forbidden", "{read:?}");
    assert_eq!(consistent_by_owner(&pool, job.id).await, i64::from(batch));
}

/// As [`consistent`], from the database itself: the job's outcome rows against each person's cancel event.
async fn consistent_by_owner(pool: &PgPool, job: Uuid) -> i64 {
    let done = count(
        pool,
        "SELECT count(*) FROM employee_bulk_job_items WHERE job_id = $1 AND state = 'done'",
        job,
    )
    .await;
    assert_eq!(
        cancel_events(pool, job).await,
        (done, done),
        "each cancelled person once"
    );
    done
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_submit_without_a_live_grant_is_refused_before_any_job_is_made(pool: PgPool) {
    // A built-in role on the account but no grant: what each batch would refuse, the submit refuses first.
    let f = crate::fixture::fixture(pool.clone()).await;
    let people = hires(&f, 2).await;
    let refused = submit(&f, "bulk-job-without-a-grant", by_ids(&people))
        .await
        .unwrap_err();
    assert_eq!(refused.status.as_u16(), 403);
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM employee_bulk_jobs WHERE org_id = $1")
        .bind(f.principal.org_id.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(jobs, 0);
}
