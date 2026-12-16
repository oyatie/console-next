// SPDX-License-Identifier: LicenseRef-Proprietary
//! A setup removal meets a later rollback of the run that made the place, and the same file
//! imported again. People and numbers are synthetic.

use console_hr_adapter_postgres::setup_removal::{SetupRemovalPlace, SetupRemovalRequest};
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::{ENTITY, SITE, roster};
use crate::harness::importer;
use crate::setup_removal::{removal, staffed, version};

/// A run rolled back after the department it created was removed: its people go, the department
/// stays ended, and the same file then imports as it did the first time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_rolls_back_after_its_department_was_removed_and_imports_again(pool: PgPool) {
    use console_hr_adapter_postgres::corrections::SecondPersonContext;
    use console_hr_adapter_postgres::import::rollback::RollbackRequest;
    let i = importer(pool).await;
    staffed(&i).await;
    let unit = "SELECT org_unit_id FROM employees WHERE org_id = $1 AND name = 'Casey Moore' AND voided_at IS NULL";
    let created: Uuid = sqlx::query_scalar(unit)
        .bind(i.org())
        .fetch_one(&i.owner)
        .await
        .unwrap();
    let at = SetupRemovalPlace {
        org_unit_id: Some(created),
        ..SetupRemovalPlace::default()
    };
    let versioned = SetupRemovalRequest {
        expected_version: version(&i, created).await,
        ..removal(at, 1)
    };
    i.f.hr
        .setup_remove_place(i.f.principal.clone(), versioned)
        .await
        .unwrap();
    let run: Uuid = sqlx::query_scalar(
        "SELECT id FROM data_import_runs WHERE org_id = $1 AND status = 'APPLIED'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let preview = (i.f.hr.preview_import_rollback(i.f.principal.clone(), run))
        .await
        .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let body = RollbackRequest {
        preview_digest: preview.preview_digest,
        acknowledged: true,
        reason_code: None,
        note: None,
        step_up: None,
    };
    let solo = SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    (i.f.hr
        .rollback_import(i.f.principal.clone(), run, body, None, solo))
    .await
    .unwrap();
    let live = "SELECT count(*) FROM employees WHERE org_id = $1 AND employment_status <> 'VOIDED'";
    assert_eq!(i.count(live).await, 0);
    let again = (i.preview(
        "labelled.xlsx",
        &[roster(ENTITY, SITE)],
        &WorkbookMappingRequest::default(),
    ))
    .await
    .unwrap()
    .run_id;
    let plan = i.dry_run(again, Decisions::default()).await;
    assert_eq!(
        i.apply(again, &plan.dry_run_digest).await.unwrap().inserted,
        3
    );
    // Casey sits again in a department of that name, a new one.
    let seated: Uuid = sqlx::query_scalar(unit)
        .bind(i.org())
        .fetch_one(&i.owner)
        .await
        .unwrap();
    assert_ne!(seated, created);
}
