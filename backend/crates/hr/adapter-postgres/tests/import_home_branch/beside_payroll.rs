// SPDX-License-Identifier: LicenseRef-Proprietary
//! An import of someone already registered, beside a payroll row that refers to them.
use super::shared::{HQ_ROW, setup_headquarters, stage_roster};
use crate::harness::importer;
use console_platform_test_support::overlap::overlap;
use sqlx::PgPool;
use std::future::ready;

/// The apply locks the person to update them, and again to give them their workplace's branch.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_import_updates_someone_whose_payroll_row_is_being_written(pool: PgPool) {
    let i = importer(pool).await;
    setup_headquarters(&i, i.f.branch).await;
    let mut untitled = HQ_ROW;
    untitled[6] = "";
    let (run, digest) = stage_roster(&i, "Roster", &[&untitled]).await;
    i.apply(run, &digest).await.unwrap();
    sqlx::raw_sql(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         UPDATE employees SET home_branch_id = NULL; COMMIT",
    )
    .execute(&i.owner)
    .await
    .unwrap();
    let (run, digest) = stage_roster(&i, "Roster", &[&HQ_ROW]).await;
    let mut row = i.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees FOR KEY SHARE")
        .execute(row.as_mut())
        .await
        .unwrap();
    let beside = overlap(&i.owner, row, ready(()), Box::pin(i.apply(run, &digest))).await;
    let report = beside.second.unwrap();
    assert_eq!((report.inserted, report.updated), (0, 1));
    assert!(beside.meanwhile, "the import waited for the payroll row");
    let routed = "SELECT count(*) FROM employees WHERE org_id = $1 AND home_branch_id IS NOT NULL";
    assert_eq!(i.count(routed).await, 1);
}
