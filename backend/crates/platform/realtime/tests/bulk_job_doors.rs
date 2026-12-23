// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bulk-job progress against Postgres: each change row carries its job's act, and a stream
//! hears a job only through the key of that act, on replay and on the live listener alike.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::*;
use console_kernel_core::{BranchScope, OrgId};
use console_platform_realtime::{
    ChangeReader, LiveDoors, PgRealtimeHub, RealtimeHubConfig, StreamFrom,
};
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;

/// A tenant with one setup and one exit job, and a hub on its runtime pool.
struct Jobs {
    org: OrgId,
    hub: Arc<PgRealtimeHub>,
    setup: String,
    exit: String,
}

async fn jobs(pool: &PgPool) -> Jobs {
    let org_id = uuid::Uuid::new_v4();
    let submitter =
        console_platform_test_support::seed_org_and_super_admin(pool, org_id, "bulk").await;
    let mut ids = Vec::new();
    for act in ["setup_delete", "exit_report"] {
        let id: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO employee_bulk_jobs (org_id,act,idempotency_key,request_fingerprint,params,requested_by,principal,authority,total) \
             VALUES ($1,$2,$3,repeat('a',64),'{}',$4,'{}','0:0',1) RETURNING id",
        )
        .bind(org_id)
        .bind(act)
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(submitter.as_uuid())
        .fetch_one(pool)
        .await
        .unwrap();
        ids.push(id.to_string());
    }
    Jobs {
        org: OrgId::from_uuid(org_id),
        hub: Arc::new(PgRealtimeHub::new(
            runtime_role_pool(pool).await,
            RealtimeHubConfig::default(),
        )),
        exit: ids.pop().unwrap(),
        setup: ids.pop().unwrap(),
    }
}

/// One committed progress hint for `job`, in its own transaction.
async fn progress(pool: &PgPool, org: OrgId, job: &str) {
    commit(
        pool,
        org,
        vec![event(
            org,
            ("employee_bulk_job", job),
            "employee.bulk_job.progress",
            None,
        )],
    )
    .await;
}

/// A directory manager's stream: ordinary read grants open no bulk-job door, only the live doors do.
fn directory(org: OrgId) -> ChangeReader {
    ChangeReader::Tenant(
        Box::new(reader(org, HR, BranchScope::All)),
        LiveDoors {
            bulk_job_acts: vec!["setup_delete"],
        },
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_jobs_progress_reaches_only_holders_of_its_acts_key(pool: PgPool) {
    let j = jobs(&pool).await;
    for job in [&j.setup, &j.exit] {
        progress(&pool, j.org, job).await;
    }
    let head: i64 = sqlx::query_scalar("SELECT MAX(seq) FROM resource_changes WHERE org_id = $1")
        // rls-arming: ok the sqlx::test owner pool reads as BYPASSRLS to observe the trigger
        .bind(j.org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut stream = j
        .hub
        .connect_stream(
            directory(j.org),
            StreamFrom {
                last_message_id: None,
                last_event_id: Some(head),
            },
        )
        .await;
    let (_, kind, id) = change(&next(&mut stream).await);
    assert_eq!((kind.as_str(), id), ("bulk_job", Some(j.setup.clone())));
    assert_eq!(hello(&mut stream).await, head);
}

/// The live listener reads each woken transaction's rows with the same act join as replay.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_live_listener_doors_each_job_by_its_act(pool: PgPool) {
    let j = jobs(&pool).await;
    let _listener = Arc::clone(&j.hub).start_postgres_listener().await.unwrap();
    let mut stream = j
        .hub
        .connect_stream(directory(j.org), StreamFrom::default())
        .await;
    hello(&mut stream).await;
    // The exit job commits first: had its hint passed the door, it would arrive first.
    progress(&pool, j.org, &j.exit).await;
    progress(&pool, j.org, &j.setup).await;
    let (_, kind, id) = change(&next(&mut stream).await);
    assert_eq!((kind.as_str(), id), ("bulk_job", Some(j.setup.clone())));
}
