// SPDX-License-Identifier: LicenseRef-Proprietary
//! Exits reported for any number of people as a background job: in batches that each fit a short transaction, each
//! person's scope read from the submitter's grants, and every change of the job reaching the submitter.

use console_hr_adapter_postgres::bulk_job::{BulkAct, EmployeeBulkJob};
use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::exits::bulk_report::BulkReportExitCasesRequest;
use console_hr_adapter_postgres::{HrError, HrService};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job::{budgeted, count};
use crate::fixture::Fixture;
use crate::registration_hires::hires;

pub(crate) const EXIT: BulkAct = BulkAct::Exit;

pub(crate) fn exits(ids: &[Uuid]) -> BulkReportExitCasesRequest {
    let items: Vec<Value> = ids.iter().map(|id| json!({ "employee_id": id })).collect();
    serde_json::from_value(json!({
        "effective_exit_date": today_kst().to_string(),
        "site_manager_note": "Synthetic exit",
        "items": items,
    }))
    .unwrap()
}

pub(crate) async fn submit(
    f: &Fixture,
    key: &str,
    body: BulkReportExitCasesRequest,
) -> Result<(EmployeeBulkJob, bool), HrError> {
    f.hr.submit_exit_report_job(f.principal.clone(), key.to_owned(), body)
        .await
}

/// The fixture with a live grant to report exits over the whole tenant.
pub(crate) async fn fixture(pool: PgPool) -> Fixture {
    let f = crate::fixture::fixture(pool.clone()).await;
    let (org, user) = (
        *f.principal.org_id.as_uuid(),
        *f.principal.user_id.as_uuid(),
    );
    crate::lifecycle_grant::grant_domain(&pool, org, user, "exit", &["view", "edit"]).await;
    f
}

/// Among the job's people: exit cases, `employee.exit.report` events, and the people those events name.
pub(crate) async fn reported(pool: &PgPool, job: Uuid) -> (i64, i64, i64) {
    sqlx::query_as(
        "WITH people AS (SELECT employee_id FROM employee_bulk_job_items WHERE job_id = $1) \
         SELECT (SELECT count(*) FROM employee_exit_cases WHERE employee_id IN (SELECT employee_id FROM people)), \
                count(*), count(DISTINCT a.target_id) \
           FROM audit_events a \
          WHERE a.action = 'employee.exit.report' \
            AND a.target_id IN (SELECT employee_id::text FROM people)",
    )
    .bind(job)
    .fetch_one(pool)
    .await
    .unwrap()
}

pub(crate) async fn item(pool: &PgPool, job: Uuid, id: Uuid) -> (String, i32, Option<String>) {
    sqlx::query_as(
        "SELECT state, attempts, code FROM employee_bulk_job_items WHERE job_id = $1 AND employee_id = $2",
    )
    .bind(job)
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A department placed under a legal entity and a workplace, so a grant over it reaches the people in it.
pub(crate) async fn department(pool: &PgPool, f: &Fixture) -> Uuid {
    let org = *f.principal.org_id.as_uuid();
    let (unit, entity, workplace) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    for (sql, binds) in [
        (
            "INSERT INTO org_units (org_id, id) VALUES ($1, $2)",
            vec![unit],
        ),
        (
            "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, \
               attributes, receipt) VALUES ($1, $2, 1, gen_random_uuid(), $3, decode(repeat('00', 32), 'hex'), \
               '{\"name\": \"Synthetic department\", \"kind\": \"department\"}', '{}')",
            vec![unit, *f.principal.user_id.as_uuid()],
        ),
        (
            "INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
             VALUES ($1, $2, true, 'MIGRATION')",
            vec![entity],
        ),
        (
            "INSERT INTO workplaces (org_id, id, legal_entity_id, needs_confirmation, created_change_mode) \
             VALUES ($1, $2, $3, true, 'MIGRATION')",
            vec![workplace, entity],
        ),
        (
            "INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, workplace_id, valid_from, \
               change_mode, command_id) VALUES ($1, $2, $3, $4, '2025-01-02', 'MIGRATION', gen_random_uuid())",
            vec![unit, entity, workplace],
        ),
    ] {
        let mut query = sqlx::query(sql).bind(org);
        for bind in binds {
            query = query.bind(bind);
        }
        query.execute(pool).await.unwrap();
    }
    unit
}

pub(crate) async fn move_into(pool: &PgPool, unit: Uuid, people: &[Uuid]) {
    sqlx::query("UPDATE employees SET org_unit_id = $1 WHERE id = ANY($2)")
        .bind(unit)
        .bind(people)
        .execute(pool)
        .await
        .unwrap();
}

/// The submitter's exit grant now covers `unit` alone: the tenant-wide one ends, one over the department begins.
pub(crate) async fn narrow_to(pool: &PgPool, f: &Fixture, unit: Uuid) {
    let ended: Uuid = sqlx::query_scalar(
        "UPDATE access_grants SET valid_to = now() - interval '1 minute' WHERE account_id = $1 RETURNING id",
    )
    .bind(f.principal.user_id.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, org_unit_id, valid_from, \
           effective_in_setup, change_mode, reason_code, granted_by) \
         SELECT org_id, account_id, role_id, 'DEPARTMENT', $2, valid_from, effective_in_setup, change_mode, \
           reason_code, granted_by FROM access_grants WHERE id = $1",
    )
    .bind(ended)
    .bind(unit)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_job_reports_1029_people_in_batches_that_each_fit_a_ten_second_transaction(
    pool: PgPool,
) {
    let base = fixture(pool.clone()).await;
    let people = hires(&base, 1029).await;
    let budget = budgeted(&pool).await;
    let f = Fixture {
        hr: HrService::new(budget.clone()),
        rt: budget,
        ..base
    };
    let (job, created) = submit(&f, "exit-job-1029-people", exits(&people))
        .await
        .unwrap();
    assert!(created);
    assert_eq!((job.act.as_str(), job.total), ("exit_report", 1029));

    f.hr.drive_bulk_jobs(f.principal.org_id, EXIT).await;

    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.refused, read.failed),
        ("done", 1029, 0, 0),
        "{read:?}"
    );
    assert_eq!(reported(&pool, job.id).await, (1029, 1029, 1029));
    let job_events = count(
        &pool,
        "SELECT count(*) FROM audit_events WHERE action = 'employee.exit.bulk_report' AND target_id = $1::text",
        job.id,
    )
    .await;
    assert_eq!(job_events, 1, "the job's own event, once, when it ends");
    // The site manager's note about the people leaving goes with the job's end; the counts stay.
    assert!(crate::bulk_job_control::forgotten(&pool, job.id).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_job_reports_only_whom_the_submitters_grant_reaches_and_reaches_the_submitter(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let people = hires(&f, 3).await;
    let unit = department(&pool, &f).await;
    move_into(&pool, unit, &people[..2]).await;
    narrow_to(&pool, &f, unit).await;
    let (job, _) = submit(&f, "exit-job-department", exits(&people))
        .await
        .unwrap();
    f.hr.drive_bulk_jobs(f.principal.org_id, EXIT).await;

    let read = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
    assert_eq!(
        (read.state.as_str(), read.done, read.refused),
        ("done", 2, 1),
        "{read:?}"
    );
    let outside = item(&pool, job.id, people[2]).await;
    assert_eq!(
        (outside.0.as_str(), outside.2.as_deref()),
        ("refused", Some("out_of_scope"))
    );
    assert_eq!(reported(&pool, job.id).await, (2, 2, 2));
    // Every change of the job also reaches its submitter by their account, whatever grant they hold.
    let topic = count(
        &pool,
        "SELECT count(*) FROM resource_changes WHERE resource_type = 'bulk_job' AND resource_id = $1::text",
        job.id,
    )
    .await;
    let own = count(
        &pool,
        "SELECT count(*) FROM resource_changes WHERE resource_type = 'bulk_job_own' \
            AND resource_id = (SELECT requested_by::text FROM employee_bulk_jobs WHERE id = $1)",
        job.id,
    )
    .await;
    assert!(topic > 0);
    assert_eq!(own, topic);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_jobs_submit_reads_live_grants_takes_ids_alone_and_keeps_its_key_to_its_act(
    pool: PgPool,
) {
    // A built-in role without a grant reaches nobody: refused before any job is made.
    let bare = crate::fixture::fixture(pool.clone()).await;
    let people = hires(&bare, 2).await;
    let refused = submit(&bare, "exit-job-no-grant", exits(&people))
        .await
        .unwrap_err();
    assert_eq!(refused.status.as_u16(), 403, "{refused:?}");

    let f = fixture(pool.clone()).await;
    let people = hires(&f, 2).await;
    let mut tied = exits(&people);
    tied.items[0].branch_id = Some(f.branch);
    let refused = submit(&f, "exit-job-tied-item", tied).await.unwrap_err();
    assert_eq!(refused.status.as_u16(), 422, "{refused:?}");

    let (job, created) = submit(&f, "exit-job-replay-key", exits(&people))
        .await
        .unwrap();
    let (again, created_again) = submit(&f, "exit-job-replay-key", exits(&people))
        .await
        .unwrap();
    assert!(created && !created_again);
    assert_eq!(job.id, again.id);
    // The same key with another act's body is a reused key, never that job.
    let other =
        f.hr.submit_setup_delete_job(
            f.principal.clone(),
            "exit-job-replay-key".to_owned(),
            crate::bulk_job::by_ids(&people),
        )
        .await
        .unwrap_err();
    assert_eq!(other.status.as_u16(), 409, "{other:?}");
    let jobs = count(
        &pool,
        "SELECT count(*) FROM employee_bulk_jobs WHERE org_id = (SELECT org_id FROM employee_bulk_jobs WHERE id = $1)",
        job.id,
    )
    .await;
    assert_eq!(jobs, 1);
}
