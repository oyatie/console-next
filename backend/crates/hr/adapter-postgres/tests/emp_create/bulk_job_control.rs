// SPDX-License-Identifier: LicenseRef-Proprietary
//! Controlling a bulk registration cancel job: a stop, a refusal of one person, who may read a job, the submitter's
//! access changing mid-job, and the queue of jobs of one act.

use std::collections::BTreeSet;

use console_hr_adapter_postgres::bulk_job::{BulkJobItemsQuery, BulkJobStep};
use console_kernel_core::{BranchScope, UserId};
use console_platform_authz::{Principal, Role};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job::{ACT, by_ids, consistent, fixture, submit};
use crate::registration_hires::hires;
use crate::void::{register, visible};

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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_stop_finishes_the_batch_and_leaves_the_rest_as_they_were(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 150).await;
    let (job, _) = submit(&f, "bulk-job-stop-running", by_ids(&people))
        .await
        .unwrap();
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, ACT).await.unwrap(),
        BulkJobStep::Progressed
    );
    // Another tenant-wide manager stops it: the job's events name them.
    let manager = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, 'Manager', $2, $3)",
    )
    .bind(manager)
    .bind(["SUPER_ADMIN"])
    .bind(f.principal.org_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let stopper = Principal::new(
        UserId::from_uuid(manager),
        f.principal.org_id,
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );
    crate::lifecycle_grant::grant_hr_basic(
        &pool,
        *f.principal.org_id.as_uuid(),
        manager,
        &["edit"],
    )
    .await;
    let stopping = f.hr.stop_bulk_job(&stopper, job.id).await.unwrap();
    assert_eq!(stopping.state, "stopping");
    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    let batch = i32::try_from(ACT.batch_size()).unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.pending),
        ("stopped", batch, 150 - batch),
        "{read:?}"
    );
    let left =
        f.hr.bulk_job_items(
            &f.principal,
            job.id,
            BulkJobItemsQuery {
                state: Some("pending".into()),
                limit: Some(500),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(left.items.len(), 150 - ACT.batch_size());
    for item in &left.items {
        assert!(
            visible(&f, item.employee_id).await,
            "{} untouched",
            item.employee_id
        );
    }
    assert_eq!(consistent(&pool, &f, job.id).await, batch);
    let ended: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE action = 'employee.setup_delete.bulk' AND target_id = ($1::uuid)::text",
    )
    .bind(job.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ended["stopped_by"], json!(manager));
    assert_eq!(ended["not_reached"], json!(150 - batch));
    assert!(
        forgotten(&pool, job.id).await,
        "a stopped job forgets its params"
    );

    // Stopped before it started: cancelled, nobody touched.
    let (queued, _) = submit(&f, "bulk-job-cancel-queued", by_ids(&people[..3]))
        .await
        .unwrap();
    let cancelled = f.hr.stop_bulk_job(&f.principal, queued.id).await.unwrap();
    assert_eq!((cancelled.state.as_str(), cancelled.done), ("cancelled", 0));
    assert!(
        forgotten(&pool, queued.id).await,
        "a cancelled job forgets its params"
    );
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, ACT).await.unwrap(),
        BulkJobStep::Idle
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_refusal_is_one_persons_outcome_and_the_job_reads_only_for_its_submitter_or_a_tenant_wide_manager(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let org = *f.principal.org_id.as_uuid();
    let kept = register(&f, "bj-refuse-1", "2026-09-01", "BJ-R01").await;
    let linked = register(&f, "bj-refuse-2", "2026-09-01", "BJ-R02").await;
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, org_id, employee_id) \
         VALUES (gen_random_uuid(), 'Synthetic Colleague', '{}', $1, $2)",
    )
    .bind(org)
    .bind(linked)
    .execute(&pool)
    .await
    .unwrap();
    let foreign = Uuid::new_v4();
    let (job, _) = submit(
        &f,
        "bulk-job-per-person-refusal",
        by_ids(&[kept, linked, foreign]),
    )
    .await
    .unwrap();
    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.refused),
        ("done", 1, 2),
        "{read:?}"
    );
    let refused =
        f.hr.bulk_job_items(
            &f.principal,
            job.id,
            BulkJobItemsQuery {
                state: Some("refused".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let codes: BTreeSet<(Uuid, Option<String>)> = refused
        .items
        .iter()
        .map(|i| (i.employee_id, i.code.clone()))
        .collect();
    assert_eq!(
        codes,
        BTreeSet::from([
            (linked, Some("account_linked".into())),
            (foreign, Some("not_found".into()))
        ])
    );
    assert!(visible(&f, linked).await);

    // Another account without the directory's tenant-wide manage authority: the job does not exist for them.
    let other = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, 'Other', '{}', $2)",
    )
    .bind(other)
    .bind(org)
    .execute(&pool)
    .await
    .unwrap();
    let stranger = Principal::new(
        UserId::from_uuid(other),
        f.principal.org_id,
        BTreeSet::new(),
        BranchScope::All,
    );
    for refusal in [
        f.hr.bulk_job(&stranger, job.id).await.map(|_| ()),
        f.hr.bulk_job_items(&stranger, job.id, BulkJobItemsQuery::default())
            .await
            .map(|_| ()),
        f.hr.stop_bulk_job(&stranger, job.id).await.map(|_| ()),
    ] {
        assert_eq!(refusal.unwrap_err().status.as_u16(), 404);
    }
    assert!(
        f.hr.my_bulk_jobs(&stranger, None)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    // With the directory's manage grant over the whole tenant, the same account reads it.
    crate::lifecycle_grant::grant_hr_basic(&pool, org, other, &["edit"]).await;
    let manager = Principal::new(
        UserId::from_uuid(other),
        f.principal.org_id,
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );
    assert_eq!(f.hr.bulk_job(&manager, job.id).await.unwrap().id, job.id);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_job_of_an_act_runs_at_a_time_and_the_next_waits_queued(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 70).await;
    let (first, _) = submit(&f, "bulk-job-queue-first", by_ids(&people[..65]))
        .await
        .unwrap();
    let (second, _) = submit(&f, "bulk-job-queue-second", by_ids(&people[65..]))
        .await
        .unwrap();
    assert_eq!(
        f.hr.bulk_job_step(f.principal.org_id, ACT).await.unwrap(),
        BulkJobStep::Progressed
    );
    let (one, two) = (
        f.hr.bulk_job(&f.principal, first.id).await.unwrap(),
        f.hr.bulk_job(&f.principal, second.id).await.unwrap(),
    );
    assert_eq!(
        (one.state.as_str(), two.state.as_str()),
        ("running", "queued")
    );
    // The job at work leads the list a screen features from, ahead of a newer one still waiting.
    let mine =
        f.hr.my_bulk_jobs(&f.principal, Some("setup_delete"))
            .await
            .unwrap();
    let order: Vec<_> = mine.items.iter().map(|j| j.id).collect();
    assert_eq!(order, vec![first.id, second.id], "the running job first");
    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
    let mine =
        f.hr.my_bulk_jobs(&f.principal, Some("setup_delete"))
            .await
            .unwrap();
    assert_eq!(
        mine.items
            .iter()
            .map(|j| (j.id, j.state.as_str(), j.done))
            .collect::<Vec<_>>(),
        vec![(second.id, "done", 5), (first.id, "done", 65)],
        "newest first"
    );
}
