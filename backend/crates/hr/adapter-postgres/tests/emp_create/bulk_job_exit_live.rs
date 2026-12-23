// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit job reads its submitter's grants at every batch, and a person the server fails on is tried again within
//! the job without holding back the rest of their batch.

use console_hr_adapter_postgres::bulk_job::BulkJobStep;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job_exit::{
    EXIT, department, exits, fixture, item, move_into, narrow_to, reported, submit,
};
use crate::registration_hires::hires;

async fn job_row(pool: &PgPool, job: Uuid) -> (String, i32, i32, i32, Option<Value>) {
    sqlx::query_as(
        "SELECT state, done, refused, total - done - refused - failed, error FROM employee_bulk_jobs WHERE id = $1",
    )
    .bind(job)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn pending(pool: &PgPool, job: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT employee_id FROM employee_bulk_job_items WHERE job_id = $1 AND state = 'pending' ORDER BY employee_id",
    )
    .bind(job)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_grant_ended_mid_job_ends_it_and_a_narrowed_one_refuses_whom_it_no_longer_reaches(
    pool: PgPool,
) {
    let batch = i32::try_from(EXIT.batch_size()).unwrap();
    // Ended: the next batch finds no reach at all, and the people not reached are left as they were.
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 150).await;
    let (job, _) = submit(&f, "exit-job-grant-ended", exits(&people))
        .await
        .unwrap();
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, EXIT).await.unwrap(),
        BulkJobStep::Progressed
    );
    sqlx::query(
        "UPDATE access_grants SET valid_to = now() - interval '1 hour' WHERE account_id = $1",
    )
    .bind(f.principal.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    f.hr.drive_bulk_jobs(f.principal.org_id, EXIT).await;
    let (state, done, _, left, error) = job_row(&pool, job.id).await;
    assert_eq!((state.as_str(), done, left), ("failed", batch, 150 - batch));
    assert_eq!(error.unwrap()["code"], "forbidden");
    let batch = i64::from(batch);
    assert_eq!(reported(&pool, job.id).await, (batch, batch, batch));

    // Narrowed to one department: of the people still to come, those in it are reported and the rest refused.
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 150).await;
    let (job, _) = submit(&f, "exit-job-grant-narrowed", exits(&people))
        .await
        .unwrap();
    f.hr.bulk_job_step(f.principal.org_id, EXIT).await.unwrap();
    let rest = pending(&pool, job.id).await;
    let unit = department(&pool, &f).await;
    move_into(&pool, unit, &rest[..20]).await;
    narrow_to(&pool, &f, unit).await;
    f.hr.drive_bulk_jobs(f.principal.org_id, EXIT).await;
    let (state, done, refused, left, _) = job_row(&pool, job.id).await;
    assert_eq!(
        (state.as_str(), i64::from(done), refused, left),
        ("done", batch + 20, 20, 0)
    );
    for id in &rest[20..] {
        assert_eq!(
            item(&pool, job.id, *id).await.2.as_deref(),
            Some("out_of_scope")
        );
    }
    assert_eq!(
        reported(&pool, job.id).await,
        (batch + 20, batch + 20, batch + 20)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_the_server_fails_on_is_retried_alone_and_their_batch_still_reports_the_rest(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 3).await;
    let (flaky, broken, plain) = (people[0], people[1], people[2]);
    // `flaky`'s case cannot be written until the job has failed on them once; `broken`'s never can.
    for sql in [
        format!(
            "CREATE FUNCTION exit_job_failing() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN \
               IF NEW.employee_id = '{flaky}' AND (SELECT attempts FROM employee_bulk_job_items \
                   WHERE employee_id = NEW.employee_id) < 1 THEN RAISE EXCEPTION 'synthetic transient failure'; END IF; \
               IF NEW.employee_id = '{broken}' THEN RAISE EXCEPTION 'synthetic lasting failure'; END IF; \
               RETURN NEW; END $$"
        ),
        "CREATE TRIGGER exit_job_failing BEFORE INSERT ON employee_exit_cases FOR EACH ROW \
           EXECUTE FUNCTION exit_job_failing()"
            .to_owned(),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    let (job, _) = submit(&f, "exit-job-transient-retry", exits(&people))
        .await
        .unwrap();
    // The first pass reports who it can; the two it failed on wait before their next try.
    f.hr.drive_bulk_jobs(f.principal.org_id, EXIT).await;
    let waiting = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (waiting.state.as_str(), waiting.done, waiting.pending),
        ("running", 1, 2)
    );
    crate::bulk_job::drive_past_waits(&f, &pool, EXIT, job.id).await;

    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.refused, read.failed),
        ("done", 2, 0, 1),
        "{read:?}"
    );
    assert_eq!(item(&pool, job.id, plain).await, ("done".into(), 0, None));
    assert_eq!(item(&pool, job.id, flaky).await, ("done".into(), 1, None));
    let (state, attempts, code) = item(&pool, job.id, broken).await;
    assert_eq!((state.as_str(), attempts), ("failed", 3));
    assert!(code.is_some());
    assert_eq!(reported(&pool, job.id).await, (2, 2, 2));
}

/// At a full batch under a ten-second transaction, one person the server always fails on is split out of the batch
/// in a few tries of the people around them: everyone else is reported and the job ends.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_failing_person_in_a_full_batch_under_the_budget_leaves_everyone_else_reported(
    pool: PgPool,
) {
    let base = fixture(pool.clone()).await;
    let people = hires(&base, EXIT.batch_size()).await;
    let broken = people[EXIT.batch_size() / 3];
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE FUNCTION exit_job_broken() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN \
           IF NEW.employee_id = '{broken}' THEN RAISE EXCEPTION 'synthetic lasting failure'; END IF; \
           RETURN NEW; END $$"
    )))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER exit_job_broken BEFORE INSERT ON employee_exit_cases FOR EACH ROW \
           EXECUTE FUNCTION exit_job_broken()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let budget = crate::bulk_job::budgeted(&pool).await;
    let f = crate::fixture::Fixture {
        hr: console_hr_adapter_postgres::HrService::new(budget.clone()),
        rt: budget,
        ..base
    };
    let (job, _) = submit(&f, "exit-job-full-batch-one-broken", exits(&people))
        .await
        .unwrap();
    crate::bulk_job::drive_past_waits(&f, &pool, EXIT, job.id).await;
    let (state, done, refused, left, _) = job_row(&pool, job.id).await;
    let others = i32::try_from(EXIT.batch_size() - 1).unwrap();
    assert_eq!(
        (state.as_str(), done, refused, left),
        ("done", others, 0, 0)
    );
    assert_eq!(item(&pool, job.id, broken).await.0, "failed");
    let others = i64::from(others);
    assert_eq!(reported(&pool, job.id).await, (others, others, others));
}
