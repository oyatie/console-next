// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department manager's exit job, as the request context builds that manager: no built-in role, grants over one
//! department. They submit by filter or by id, follow their own job, and read the names their grants reach.

use std::collections::BTreeSet;

use console_hr_adapter_postgres::bulk_job::BulkJobItemsQuery;
use console_kernel_core::{BranchScope, UserId};
use console_platform_authz::access::{NodeKind, ScopeGrant};
use console_platform_authz::{Feature, Principal};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job_exit::{EXIT, department, exits, move_into};
use crate::fixture::Fixture;
use crate::registration_hires::hires;

/// A refused row: the person, its refusal code, and whether a name and a number were shown.
type Seen<'a> = (Uuid, Option<&'a str>, Option<&'a str>, Option<&'a str>);

/// The account's grants (exit and the directory's read) now cover `unit` alone.
async fn narrow_all_to(pool: &PgPool, f: &Fixture, unit: Uuid) {
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE access_grants SET valid_to = now() - interval '1 minute' WHERE account_id = $1 RETURNING id",
    )
    .bind(f.principal.user_id.as_uuid())
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(ended.len(), 2);
    sqlx::query(
        "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, org_unit_id, valid_from, \
           effective_in_setup, change_mode, reason_code, granted_by) \
         SELECT org_id, account_id, role_id, 'DEPARTMENT', $2, valid_from, effective_in_setup, change_mode, \
           reason_code, granted_by FROM access_grants WHERE id = ANY($1)",
    )
    .bind(&ended)
    .bind(unit)
    .execute(pool)
    .await
    .unwrap();
}

/// The session a department manager gets: no built-in role and no branch, each key held over the department.
fn manager(f: &Fixture, account: UserId, unit: Uuid) -> Principal {
    let over = |feature| ScopeGrant {
        feature,
        kind: NodeKind::Department,
        id: unit,
    };
    Principal::new(
        account,
        f.principal.org_id,
        BTreeSet::new(),
        BranchScope::Branches(BTreeSet::new()),
    )
    .with_scope_grants(vec![
        over(Feature::ExitCaseReport),
        over(Feature::EmployeeDirectoryRead),
    ])
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_managers_exit_job_reaches_their_department_and_they_follow_it(pool: PgPool) {
    let f = crate::fixture::fixture(pool.clone()).await;
    let (org, user) = (
        *f.principal.org_id.as_uuid(),
        *f.principal.user_id.as_uuid(),
    );
    crate::lifecycle_grant::grant_domain(&pool, org, user, "exit", &["view", "edit"]).await;
    crate::lifecycle_grant::grant_hr_basic(&pool, org, user, &["view"]).await;
    let people = hires(&f, 3).await;
    let unit = department(&pool, &f).await;
    move_into(&pool, unit, &people[..2]).await;
    // One of the department's people already has an open exit: refused at the job, by name.
    f.hr.bulk_report_exit_cases(
        f.principal.clone(),
        "exit-job-scoped-open-case".to_owned(),
        exits(&people[1..2]),
    )
    .await
    .unwrap();
    narrow_all_to(&pool, &f, unit).await;
    let me = manager(&f, f.principal.user_id, unit);

    // "Everyone the filter matches" resolves within the department: two people, not three.
    let stamp = crate::bulk_job_selection::roster_stamp(&f, &me).await;
    let by_filter = || {
        serde_json::from_value(json!({
            "effective_exit_date": console_hr_adapter_postgres::clock::today_kst().to_string(),
            "site_manager_note": "Synthetic exit",
            "selection": { "query": {}, "exclude_employee_ids": [], "expected_count": 2, "expected_roster_stamp": stamp },
        }))
        .unwrap()
    };
    // One member of the department leaves and another joins between review and submit: the same count, other people.
    let swap = |leaving: Uuid, arriving: Uuid| {
        sqlx::query(
            "UPDATE employees SET org_unit_id = CASE WHEN id = $1 THEN NULL ELSE $2 END WHERE id IN ($1, $3)",
        )
        .bind(leaving)
        .bind(unit)
        .bind(arriving)
        .execute(&pool)
    };
    swap(people[1], people[2]).await.unwrap();
    let stale =
        f.hr.submit_exit_report_job(me.clone(), "exit-job-scoped-stale".to_owned(), by_filter())
            .await
            .unwrap_err();
    assert_eq!(
        (stale.status.as_u16(), stale.code),
        (409, "bulk_selection_changed")
    );
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM employee_bulk_jobs WHERE org_id = $1")
        .bind(me.org_id.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(jobs, 0, "nothing was written");
    swap(people[2], people[1]).await.unwrap();
    let (filtered, _) =
        f.hr.submit_exit_report_job(me.clone(), "exit-job-scoped-filter".to_owned(), by_filter())
            .await
            .unwrap();
    assert_eq!(filtered.total, 2);
    // Its own submitter stops it before it starts.
    let stopped = f.hr.stop_bulk_job(&me, filtered.id).await.unwrap();
    assert_eq!(stopped.state, "cancelled");

    // By id, someone outside the department too: refused at the job, never named.
    let (job, _) =
        f.hr.submit_exit_report_job(me.clone(), "exit-job-scoped-ids".to_owned(), exits(&people))
            .await
            .unwrap();
    f.hr.drive_bulk_jobs(f.principal.org_id, EXIT).await;
    let read = f.hr.bulk_job(&me, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.refused),
        ("done", 1, 2),
        "{read:?}"
    );
    let mine = f.hr.my_bulk_jobs(&me, Some("exit_report")).await.unwrap();
    assert_eq!(mine.items.first().map(|j| j.id), Some(job.id));
    let refused =
        serde_json::from_value::<BulkJobItemsQuery>(json!({ "state": "refused" })).unwrap();
    let page = f.hr.bulk_job_items(&me, job.id, refused).await.unwrap();
    let seen: Vec<Seen<'_>> = page
        .items
        .iter()
        .map(|i| {
            (
                i.employee_id,
                i.code.as_deref(),
                i.name.as_deref().map(|_| "named"),
                i.employee_number.as_deref().map(|_| "numbered"),
            )
        })
        .collect();
    let mut expected = vec![
        (
            people[1],
            Some("exit_case_open"),
            Some("named"),
            Some("numbered"),
        ),
        (people[2], Some("out_of_scope"), None, None),
    ];
    expected.sort();
    assert_eq!(seen, expected);

    // Another department manager does not see the job at all.
    let other = manager(&f, UserId::new(), unit);
    assert_eq!(
        f.hr.bulk_job(&other, job.id)
            .await
            .unwrap_err()
            .status
            .as_u16(),
        404
    );

    // Once the grants that reached them end, a refusal no longer says why either: its message can carry a date or
    // another private fact about the person.
    sqlx::query(
        "UPDATE access_grants SET valid_to = now() - interval '1 minute' WHERE account_id = $1 AND valid_to IS NULL",
    )
    .bind(me.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let refused =
        serde_json::from_value::<BulkJobItemsQuery>(json!({ "state": "refused" })).unwrap();
    let after = f.hr.bulk_job_items(&me, job.id, refused).await.unwrap();
    assert_eq!(after.items.len(), 2);
    for item in after.items {
        assert!(
            item.name.is_none() && item.employee_number.is_none() && item.message.is_none(),
            "{item:?}"
        );
        assert_eq!(item.code.as_deref(), Some("out_of_scope"));
    }
}
