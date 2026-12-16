// SPDX-License-Identifier: LicenseRef-Proprietary
//! In setup a run's rollback takes later setup edits and work records with it (owner: history
//! never blocks a setup undo); after go-live they hold it (rollback_2_journey).
use super::*;

/// In setup an edit made after the preview does not hold the rollback: the old preview is stale,
/// and the new one takes the edit back with the run.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_rollback_takes_a_later_edit_back_with_the_run(pool: PgPool) {
    use console_platform_test_support::soft_passkey::passkey_service;
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let i = importer(pool).await;
    let (run, employee) = updated_job_run(&i, None).await;
    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await
            .unwrap();
    assert!(preview.blockers.is_empty());
    let version: OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE org_id=$1 AND id=$2")
            .bind(i.org())
            .bind(employee)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let correction = serde_json::from_value(serde_json::json!({
        "expected_updated_at": version.format(&Rfc3339).unwrap(),
        "changes": {"job": "생산 관리"}, "reason_code": "DATA_ENTRY_ERROR",
    }))
    .unwrap();
    i.f.hr
        .correct_employee(
            i.f.principal.clone(),
            &passkey_service(),
            employee,
            correction,
            SOLO,
        )
        .await
        .unwrap();
    let changed =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await
            .unwrap();
    assert!(changed.blockers.is_empty(), "{:?}", changed.blockers);
    assert_ne!(changed.preview_digest, preview.preview_digest);
    assert_refused(
        &i,
        run,
        command(&preview.preview_digest),
        SOLO,
        409,
        "rows_changed_since_preview",
    )
    .await;
    let fresh = command(&changed.preview_digest);
    (i.f.hr
        .rollback_import(i.f.principal.clone(), run, fresh, None, SOLO))
    .await
    .unwrap();
    let (job, before): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT e.job, s.before->>'job' FROM employees e JOIN import_run_row_snapshots s \
           ON s.org_id = e.org_id AND s.employee_id = e.id AND s.run_id = $3 \
         WHERE e.org_id = $1 AND e.id = $2",
    )
    .bind(i.org())
    .bind(employee)
    .bind(run)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert!(before.is_some());
    assert_eq!(job, before, "the later edit went back with the run");
}

/// In setup a work record does not hold the run's rollback: the person it registered is voided
/// with the record kept as history.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_work_record_goes_back_with_the_run(pool: PgPool) {
    let i = importer(pool).await;
    let run = applied(&i).await;
    sqlx::query(
        "INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,effective_date,from_status,to_status,comment,created_by) \
         SELECT org_id,id,'PROMOTE',hire_date,'ACTIVE','ACTIVE','test',$2 FROM employees WHERE org_id=$1",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await
            .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let body = command(&preview.preview_digest);
    (i.f.hr
        .rollback_import(i.f.principal.clone(), run, body, None, SOLO))
    .await
    .unwrap();
    let left = i
        .count("SELECT count(*) FROM employees WHERE org_id = $1 AND voided_at IS NULL")
        .await;
    assert_eq!(left, 0);
    let kept = i
        .count("SELECT count(*) FROM employee_lifecycle_events WHERE org_id = $1 AND event_type = 'PROMOTE'")
        .await;
    assert_eq!(kept, 1);
}

/// A person merged into someone the run inserted holds the rollback even in setup: voiding the
/// kept record would leave the merged one pointing at a tombstone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_merge_into_a_run_person_holds_the_rollback(pool: PgPool) {
    use crate::crews_grant::applied;
    let i = importer(pool).await;
    let head = ["Employee Number", "Employee Name", "Hire Date"];
    applied(
        &i,
        "first.xlsx",
        &[&head, &["Q-1", "Quinn Twin", "2024-03-04"]],
    )
    .await;
    let run = applied(
        &i,
        "second.xlsx",
        &[&head, &["P-1", "Parker Twin", "2024-03-04"]],
    )
    .await;
    let (q, p) = (
        i.person("Quinn Twin").await.0,
        i.person("Parker Twin").await.0,
    );
    sqlx::query(
        "WITH merge AS (INSERT INTO employee_identity_resolutions (org_id, employee_id, verdict, \
           merged_into_employee_id, reason_code, resolved_by, step_up_assertion_id) \
           VALUES ($1, $2, 'SAME', $3, 'DUPLICATE', $4, gen_random_uuid())) \
         UPDATE employees SET merged_into_employee_id = $3 WHERE org_id = $1 AND id = $2",
    )
    .bind(i.org())
    .bind(q)
    .bind(p)
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await
            .unwrap();
    let blockers = serde_json::to_value(&preview.blockers).unwrap();
    let held = blockers
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["kind"] == "changed_since");
    assert!(held, "{blockers}");
    assert!(preview.allowed.is_empty());
    // Sent anyway, the rollback is refused, and the kept person stays.
    let body = console_hr_adapter_postgres::import::rollback::RollbackRequest {
        preview_digest: preview.preview_digest,
        acknowledged: true,
        reason_code: None,
        note: None,
        step_up: None,
    };
    let solo = console_hr_adapter_postgres::corrections::SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    let rolled = (i.f.hr).rollback_import(i.f.principal.clone(), run, body, None, solo);
    assert_eq!(rolled.await.unwrap_err().status, http::StatusCode::CONFLICT);
    assert_eq!(i.person("Parker Twin").await.2, "ACTIVE");
}
