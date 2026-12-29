// SPDX-License-Identifier: LicenseRef-Proprietary
//! An undo beside somebody else's import: whoever asks for it is told who has the lock, and the job itself waits.
use console_hr_adapter_postgres::HrError;
use console_platform_db::watch_busy;

use super::*;
use crate::apply_timeout::{note_caps, seen_caps};
use crate::harness::Importer;

async fn ask(i: &Importer, run: Uuid, digest: &str) -> Result<(), HrError> {
    (i.f.hr)
        .start_import_rollback(i.f.principal.clone(), run, command(digest), None, SOLO)
        .await
        .map(drop)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_undo_beside_an_import_is_told_so_and_its_job_waits_as_long_as_an_apply(pool: PgPool) {
    // What the server sets on its own connections: whoever asks waits for a lock only so long.
    sqlx::raw_sql(
        "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET lock_timeout = 500', current_database()); END $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    let i = importer(pool).await;
    let run = applied(&i).await;
    let preview = (i.f.hr)
        .preview_import_rollback(i.f.principal.clone(), run)
        .await
        .unwrap();

    let mut import = i.owner.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{}", i.org()))
        .execute(import.as_mut())
        .await
        .unwrap();
    let (asked, busy) = watch_busy(ask(&i, run, &preview.preview_digest)).await;
    assert!(asked.is_err());
    assert_eq!(busy, Some("recording_busy"));
    import.rollback().await.unwrap();

    ask(&i, run, &preview.preview_digest).await.unwrap();
    note_caps(&i.owner).await;
    crate::harness::with_driver_slot(i.f.hr.drive_import_rollback(i.f.principal.org_id, run))
        .await
        .unwrap();
    assert_eq!(seen_caps(&i.owner).await, ["10min/10min/10min"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_pass_over_all_tenants_leaves_an_undo_whose_tenant_records_to_the_next_one(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let run = applied(&i).await;
    let preview = (i.f.hr)
        .preview_import_rollback(i.f.principal.clone(), run)
        .await
        .unwrap();
    ask(&i, run, &preview.preview_digest).await.unwrap();
    let job = async || {
        let run = i.f.hr.import_run(i.f.principal.clone(), run).await.unwrap();
        run.rollback.job.unwrap().state
    };

    // Its own driver, or an import: whoever has the lock may keep it for minutes, and other tenants' work is due.
    let mut recording = i.owner.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{}", i.org()))
        .execute(recording.as_mut())
        .await
        .unwrap();
    let pass = crate::harness::with_driver_slot(i.f.hr.resume_import_rollbacks());
    let ended = tokio::time::timeout(std::time::Duration::from_secs(20), pass).await;
    assert_eq!(ended.expect("the pass waits for nobody").unwrap(), 0);
    assert_eq!(job().await, "queued");

    recording.rollback().await.unwrap();
    let pass = crate::harness::with_driver_slot(i.f.hr.resume_import_rollbacks());
    assert_eq!(pass.await.unwrap(), 1);
    assert_eq!(job().await, "done");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_undo_that_cannot_run_stops_none_after_it(pool: PgPool) {
    let i = importer(pool).await;
    let run = applied(&i).await;
    // Found before the other one in each pass, and it cannot even be marked as failed.
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         INSERT INTO data_import_runs (org_id, entity_type, status, source_filename, source_format, source_sha256, \
           pay_period_start, pay_period_end, rollback_job) \
         VALUES ('{}', 'employee_hr', 'APPLIED', 'other.xlsx', 'xlsx', repeat('a', 64), '2026-11-01', '2026-11-30', \
           '{{\"state\": \"queued\"}}'); COMMIT",
        i.org()
    )))
    .execute(&i.owner)
    .await
    .unwrap();
    let preview = (i.f.hr)
        .preview_import_rollback(i.f.principal.clone(), run)
        .await
        .unwrap();
    ask(&i, run, &preview.preview_digest).await.unwrap();
    let pass = crate::harness::with_driver_slot(i.f.hr.resume_import_rollbacks());
    assert_eq!(pass.await.unwrap(), 1);
}
