// SPDX-License-Identifier: LicenseRef-Proprietary
//! The SETUP delete of many people in one request: everyone who can be cancelled is, as one by
//! one, and everyone refused keeps their record and comes back with the refusal's code.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::registration_void::{
    BulkSetupDeleteRequest, BulkSetupDeleteResponse, MAX_SETUP_DELETES,
};
use console_kernel_core::{BranchScope, UserId};
use console_platform_authz::access::{NodeKind, ScopeGrant};
use console_platform_authz::{Feature, Principal, Role};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::fixture::{Fixture, fixture};
use crate::void::{code, delete_body, go_live, register, tombstone, version, visible};

fn body(ids: &[Uuid]) -> BulkSetupDeleteRequest {
    serde_json::from_value(json!({ "employee_ids": ids })).unwrap()
}

async fn bulk(f: &Fixture, ids: &[Uuid]) -> Result<BulkSetupDeleteResponse, HrError> {
    f.hr.bulk_setup_delete_employees(f.principal.clone(), body(ids))
        .await
}

/// Resolves `duplicate` as the person `kept` is, as the product writes it.
async fn merge(pool: &PgPool, f: &Fixture, duplicate: Uuid, kept: Uuid) {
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

/// Each person's answer: `None` when cancelled, else the refusal's code.
fn answers(done: &BulkSetupDeleteResponse) -> BTreeMap<Uuid, Option<&'static str>> {
    done.results
        .iter()
        .map(|r| (r.employee_id, if r.ok { None } else { r.code }))
        .collect()
}

async fn audits(pool: &PgPool, action: &str, target: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action = $1 AND target_id = $2")
        .bind(action)
        .bind(target.to_string())
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_setup_delete_cancels_everyone_it_can_and_names_each_refusal(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let org = *f.principal.org_id.as_uuid();
    let first = register(&f, "bk-1", "2026-09-01", "B-001").await;
    let second = register(&f, "bk-2", "2026-09-01", "B-002").await;
    // A former person inside the worker register period: before go-live the company's own
    // register is the register of record, so the one-button dialog asks nothing about it.
    let former = register(&f, "bk-3", "2025-01-02", "B-003").await;
    sqlx::query(
        "UPDATE employees SET employment_status = 'EXITED', \
         exit_date = to_char((now() AT TIME ZONE 'Asia/Seoul')::date - 30, 'YYYY-MM-DD') WHERE id = $1",
    )
    .bind(former)
    .execute(&pool)
    .await
    .unwrap();
    let linked = register(&f, "bk-4", "2026-09-01", "B-004").await;
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, org_id, employee_id) \
         VALUES (gen_random_uuid(), 'Synthetic Colleague', '{}', $1, $2)",
    )
    .bind(org)
    .bind(linked)
    .execute(&pool)
    .await
    .unwrap();
    let kept = register(&f, "bk-5", "2026-09-01", "B-005").await;
    let duplicate = register(&f, "bk-6", "2026-09-01", "B-006").await;
    merge(&pool, &f, duplicate, kept).await;
    let gone = register(&f, "bk-7", "2026-09-01", "B-007").await;
    f.hr.setup_delete_employee(
        f.principal.clone(),
        gone,
        delete_body(version(&pool, gone).await, false),
    )
    .await
    .unwrap();
    let elsewhere = fixture(pool.clone()).await;
    let foreign = register(&elsewhere, "bk-8", "2026-09-01", "B-008").await;

    let asked = [first, linked, kept, gone, foreign, former, second, first];
    let done = bulk(&f, &asked).await.unwrap();

    let expected = BTreeMap::from([
        (first, None),
        (second, None),
        (former, None),
        (linked, Some("account_linked")),
        (kept, Some("employee_merged_into")),
        (gone, Some("not_found")),
        (foreign, Some("not_found")),
    ]);
    assert_eq!(answers(&done), expected, "one answer per distinct id");
    let order: Vec<Uuid> = done.results.iter().map(|r| r.employee_id).collect();
    assert!(order.is_sorted(), "answers come in id order");
    assert!(
        done.results.iter().all(|r| r.ok || r.message.is_some()),
        "every refusal carries its message"
    );
    for id in [first, second, former] {
        assert!(
            !visible(&f, id).await,
            "a cancelled person leaves every read"
        );
        assert!(
            tombstone(&pool, id).await.4,
            "their personal data is destroyed"
        );
        assert_eq!(audits(&pool, "employee.setup_delete", id).await, 1);
    }
    // Nobody was asked about the former person's register: their row says the setup phase kept it.
    let basis: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_snap->'register_kept_basis' FROM audit_events \
         WHERE action = 'employee.setup_delete' AND target_id = $1",
    )
    .bind(former.to_string())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(basis, vec![json!("setup_phase")]);
    for id in [linked, kept] {
        assert!(visible(&f, id).await, "a refused person keeps their record");
        assert_eq!(audits(&pool, "employee.setup_delete", id).await, 0);
    }
    assert!(
        visible(&elsewhere, foreign).await,
        "another tenant's person is untouched"
    );
    let batch: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.setup_delete.bulk'",
    )
    .bind(org)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        batch,
        vec![json!({ "requested": 7, "cancelled": 3, "refused": 4 })]
    );
    // Their employee numbers are free again, as after one delete.
    register(&f, "bk-9", "2026-09-01", "B-001").await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_setup_delete_is_refused_whole_after_go_live_without_the_door_or_over_the_cap(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let org = *f.principal.org_id.as_uuid();
    let id = register(&f, "bg-1", "2026-09-01", "G-001").await;

    // Over the most one request may name: refused as sent, before anyone is touched.
    let over: Vec<Uuid> = std::iter::once(id)
        .chain((0..MAX_SETUP_DELETES).map(|_| Uuid::new_v4()))
        .collect();
    assert_eq!(code(bulk(&f, &over).await), (422, "validation"));

    // The tenant's import row limit does not bound it: a selection over one request's size goes
    // as several requests, so only the request size is capped.
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'import.apply.max_rows', to_jsonb(100::BIGINT), $2, 'TEST')",
    )
    .bind(org)
    .bind(*f.principal.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let unknown: Vec<Uuid> = (0..101).map(|_| Uuid::new_v4()).collect();
    let answered = bulk(&f, &unknown).await.unwrap();
    assert!(
        answered.results.iter().all(|r| r.code == Some("not_found")),
        "101 people over a row limit of 100 are answered one by one"
    );
    assert_eq!(code(bulk(&f, &[]).await), (422, "validation"));

    // Without org-wide employee_directory_manage.
    let member = Principal::new(
        UserId::new(),
        f.principal.org_id,
        BTreeSet::from([Role::Member]),
        BranchScope::All,
    );
    let refused = f.hr.bulk_setup_delete_employees(member, body(&[id])).await;
    assert_eq!(code(refused).0, 403);
    assert!(visible(&f, id).await);

    go_live(&pool, org).await;
    assert_eq!(code(bulk(&f, &[id]).await), (409, "phase_not_setup"));
    assert!(visible(&f, id).await, "nothing is written after go-live");
    assert_eq!(audits(&pool, "employee.setup_delete", id).await, 0);
}

/// A holder of employee_directory_manage over one workplace only is refused the whole request,
/// for people inside its workplace and outside it alike: the door acts on the tenant, and nothing
/// is cancelled or audited.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_setup_delete_needs_the_grant_over_the_whole_tenant(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let org = *f.principal.org_id.as_uuid();
    let inside = register(&f, "bs-1", "2026-09-01", "S-001").await;
    let mut unplaced = f.body("bs-2", "REGULAR");
    unplaced.org_unit_id = None;
    unplaced.employee_number = "S-002".into();
    let outside = f.create(unplaced).await.unwrap().employee.id;
    let scoped = Principal::new(
        f.principal.user_id,
        f.principal.org_id,
        Default::default(),
        BranchScope::All,
    )
    .with_scope_grants(vec![ScopeGrant {
        feature: Feature::EmployeeDirectoryManage,
        kind: NodeKind::Workplace,
        id: f.unit,
    }]);
    for asked in [vec![inside], vec![inside, outside]] {
        let refused =
            f.hr.bulk_setup_delete_employees(scoped.clone(), body(&asked))
                .await;
        assert_eq!(code(refused), (403, "scope_tenant_wide_only"));
    }
    for id in [inside, outside] {
        assert!(visible(&f, id).await, "nobody is cancelled");
        assert_eq!(audits(&pool, "employee.setup_delete", id).await, 0);
    }
    let batches: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'employee.setup_delete.bulk'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(batches, 0, "no batch is recorded");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_bulk_setup_deletes_over_the_same_people_cancel_each_once(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let mut people = Vec::new();
    for n in 0..6 {
        people.push(register(&f, &format!("bc-{n}"), "2026-09-01", &format!("C-00{n}")).await);
    }
    // Overlapping, and named in opposite orders.
    let one: Vec<Uuid> = people[..4].to_vec();
    let two: Vec<Uuid> = people[2..].iter().rev().copied().collect();
    let within = Duration::from_secs(60);
    let (a, b) = tokio::join!(
        tokio::time::timeout(within, bulk(&f, &one)),
        tokio::time::timeout(within, bulk(&f, &two)),
    );
    let (a, b) = (a.expect("no deadlock"), b.expect("no deadlock"));
    let mut cancelled = BTreeMap::<Uuid, usize>::new();
    for answer in [a, b] {
        match answer {
            Ok(done) => {
                for r in &done.results {
                    if r.ok {
                        *cancelled.entry(r.employee_id).or_default() += 1;
                    } else {
                        assert_eq!(r.code, Some("not_found"), "only the other's cancels refuse");
                    }
                }
            }
            // The other held the tenant's recording lock past the wait: refused whole.
            Err(e) => assert_eq!((e.status.as_u16(), e.code), (409, "import_applying")),
        }
    }
    for id in &people {
        let times = cancelled.get(id).copied().unwrap_or(0);
        assert!(times <= 1, "never cancelled twice");
        assert_eq!(
            audits(&pool, "employee.setup_delete", *id).await,
            i64::try_from(times).unwrap()
        );
        assert_eq!(visible(&f, *id).await, times == 0);
    }
    assert!(!cancelled.is_empty(), "one of the two went through");
}

/// An import's apply holds the tenant's recording lock while it records people: a bulk delete waits
/// for it two seconds at most, then is refused whole, and goes through once the apply lets go.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_setup_delete_is_refused_whole_while_an_import_records_people(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let org = *f.principal.org_id.as_uuid();
    let id = register(&f, "bl-1", "2026-09-01", "L-001").await;
    let mut apply = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{org}"))
        .execute(apply.as_mut())
        .await
        .unwrap();
    assert_eq!(code(bulk(&f, &[id]).await), (409, "import_applying"));
    apply.rollback().await.unwrap();
    assert!(visible(&f, id).await, "nobody is cancelled");
    assert_eq!(audits(&pool, "employee.setup_delete", id).await, 0);
    let done = bulk(&f, &[id]).await.unwrap();
    assert!(
        done.results[0].ok,
        "the same request goes through once the lock is free"
    );
}

/// Two records of one person, both selected: both go, whichever id is first, at once and as a job.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_selection_takes_both_records_of_one_person(pool: PgPool) {
    let f = crate::bulk_job::fixture(pool.clone()).await;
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
            let (job, _) =
                crate::bulk_job::submit(&f, "bulk-job-both-records", crate::bulk_job::by_ids(&ids))
                    .await
                    .unwrap();
            f.hr.drive_bulk_jobs(f.principal.org_id, crate::bulk_job::ACT)
                .await;
            assert_eq!(crate::bulk_job::consistent(&pool, &f, job.id).await, 4);
        } else {
            let done = bulk(&f, &ids).await.unwrap();
            assert_eq!(answers(&done), ids.iter().map(|&id| (id, None)).collect());
            assert!(done.results.is_sorted_by_key(|r| r.employee_id));
        }
    }
}
