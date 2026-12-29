// SPDX-License-Identifier: LicenseRef-Proprietary
//! The SETUP delete of two records that were resolved as one person. Synthetic data.

use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job::{ACT, by_ids, consistent, fixture, submit};
use crate::fixture::Fixture;
use crate::void::register;
use crate::void_bulk::{answers, bulk};

/// Resolves `duplicate` as the person `kept` is, as the product writes it.
pub(crate) async fn merge(pool: &PgPool, f: &Fixture, duplicate: Uuid, kept: Uuid) {
    sqlx::query(
        "INSERT INTO employee_identity_resolutions (org_id, employee_id, verdict, \
           merged_into_employee_id, reason_code, resolved_by, step_up_assertion_id) \
         VALUES ($1, $2, 'SAME', $3, 'DUPLICATE', $4, gen_random_uuid())",
    )
    .bind(f.principal.org_id.as_uuid())
    .bind(duplicate)
    .bind(kept)
    .bind(*f.principal.user_id.as_uuid())
    .execute(pool)
    .await
    .unwrap();
}

/// Two records of one person, both selected: both go, whichever id is first, at once and as a job.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_selection_takes_both_records_of_one_person(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    for as_job in [false, true] {
        let mut kept_first = [Uuid::nil(); 2];
        let mut kept_last = [Uuid::nil(); 2];
        for (n, pair) in [&mut kept_first, &mut kept_last].into_iter().enumerate() {
            for (m, id) in pair.iter_mut().enumerate() {
                let key = format!("pair-{as_job}-{n}{m}");
                *id = register(&f, &key, "2026-09-01", &key).await;
            }
            pair.sort();
        }
        merge(&pool, &f, kept_first[1], kept_first[0]).await;
        merge(&pool, &f, kept_last[0], kept_last[1]).await;
        let ids = [kept_first, kept_last].concat();
        if as_job {
            let (job, _) = submit(&f, "bulk-job-both-records", by_ids(&ids))
                .await
                .unwrap();
            f.hr.drive_bulk_jobs(f.principal.org_id, ACT).await;
            assert_eq!(consistent(&pool, &f, job.id).await, 4);
        } else {
            let done = bulk(&f, &ids).await.unwrap();
            assert_eq!(answers(&done), ids.iter().map(|&id| (id, None)).collect());
            assert!(done.results.is_sorted_by_key(|r| r.employee_id));
        }
    }
}
