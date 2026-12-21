// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bulk-job progress against Postgres: each change row carries its job's act, and a stream
//! hears a job only through the key of that act.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::*;
use console_kernel_core::{BranchScope, OrgId};
use console_platform_realtime::{PgRealtimeHub, RealtimeHubConfig, StreamFrom};
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;

/// A bulk job's progress reaches a stream only through the key of that job's own act, read with the change row.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_jobs_progress_reaches_only_holders_of_its_acts_key(pool: PgPool) {
    let org_id = uuid::Uuid::new_v4();
    let submitter =
        console_platform_test_support::seed_org_and_super_admin(&pool, org_id, "bulk").await;
    let org = OrgId::from_uuid(org_id);
    let hub = Arc::new(PgRealtimeHub::new(
        runtime_role_pool(&pool).await,
        RealtimeHubConfig::default(),
    ));
    let mut jobs = Vec::new();
    for act in ["setup_delete", "exit_report"] {
        let id: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO employee_bulk_jobs (org_id,act,idempotency_key,request_fingerprint,params,requested_by,principal,authority,total) \
             VALUES ($1,$2,$3,repeat('a',64),'{}',$4,'{}','0:0',1) RETURNING id",
        )
        .bind(org_id)
        .bind(act)
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(submitter.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
        commit(
            &pool,
            org,
            vec![event(
                org,
                ("employee_bulk_job", &id.to_string()),
                "employee.bulk_job.progress",
                None,
            )],
        )
        .await;
        jobs.push(id.to_string());
    }
    let head: i64 = sqlx::query_scalar("SELECT MAX(seq) FROM resource_changes WHERE org_id = $1")
        // rls-arming: ok the sqlx::test owner pool reads as BYPASSRLS to observe the trigger
        .bind(org_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let directory = console_platform_realtime::ChangeReader::Tenant(
        // Ordinary read grants open no bulk-job door: only the stream's live doors do.
        Box::new(reader(org, HR, BranchScope::All)),
        console_platform_realtime::LiveDoors {
            bulk_job_acts: vec!["setup_delete"],
        },
    );
    let mut stream = hub
        .connect_stream(
            directory,
            StreamFrom {
                last_message_id: None,
                last_event_id: Some(head),
            },
        )
        .await;
    let (_, kind, id) = change(&next(&mut stream).await);
    assert_eq!((kind.as_str(), id), ("bulk_job", Some(jobs[0].clone())));
    assert_eq!(hello(&mut stream).await, head);
}
