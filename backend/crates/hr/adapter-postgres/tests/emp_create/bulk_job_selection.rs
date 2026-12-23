// SPDX-License-Identifier: LicenseRef-Proprietary
//! "Everyone the filter matches" is bound to the people the caller reviewed: the count they confirmed and the roster
//! stamp of that list. A swap that keeps the count, a stale count or a missing stamp writes no job.

use console_hr_adapter_postgres::registration_void::BulkSetupDeleteRequest;
use console_platform_authz::Principal;
use serde_json::json;
use sqlx::PgPool;

use crate::bulk_job::{ACT, fixture, submit};
use crate::fixture::Fixture;
use crate::registration_hires::hires;
use crate::void::{register, visible};

/// The roster stamp of everyone `principal` sees, as the roster read hands it to the bulk bar.
pub(crate) async fn roster_stamp(f: &Fixture, principal: &Principal) -> String {
    let query = serde_json::from_value(json!({ "with_roster_stamp": true, "limit": 1 })).unwrap();
    f.hr.list_employees(principal.clone(), query)
        .await
        .unwrap()
        .roster_stamp
        .unwrap()
}

pub(crate) fn by_filter(expected_count: usize, stamp: &str) -> BulkSetupDeleteRequest {
    serde_json::from_value(json!({
        "selection": { "query": {}, "exclude_employee_ids": [], "expected_count": expected_count, "expected_roster_stamp": stamp }
    }))
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_filter_is_frozen_at_submit_and_bound_to_the_count_the_caller_confirmed(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 5).await;
    let stamp = roster_stamp(&f, &f.principal).await;
    let changed = submit(&f, "bulk-job-count-binding-1", by_filter(4, &stamp))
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

    let mut missing = by_filter(5, &stamp);
    missing.selection.as_mut().unwrap().expected_roster_stamp = None;
    assert_eq!(
        submit(&f, "bulk-job-no-stamp", missing)
            .await
            .unwrap_err()
            .code,
        "bulk_selection_changed"
    );
    let (job, _) = submit(&f, "bulk-job-count-binding-2", by_filter(5, &stamp))
        .await
        .unwrap();
    assert_eq!(job.total, 5);
    // Someone registered after the submit is not in the job: its people were frozen then.
    let late = register(&f, "bj-late", "2026-09-01", "BJ-LATE").await;
    let (replayed, created) = submit(&f, "bulk-job-count-binding-2", by_filter(5, &stamp))
        .await
        .unwrap();
    assert!(!created);
    assert_eq!(replayed.id, job.id);
    f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!((read.state.as_str(), read.done), ("done", 5));
    assert!(visible(&f, late).await);
    assert!(!visible(&f, people[0]).await);
}
