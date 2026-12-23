// SPDX-License-Identifier: LicenseRef-Proprietary
//! Settling a run whose people are already committed, beside an HR change of one of them.
use console_platform_test_support::overlap::overlap;
use sqlx::PgPool;
use std::future::ready;

use crate::harness::{decisions, importer};
use crate::setup_holds::staged;

/// The leave the settle records keeps what the change it waited for wrote.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settled_leave_keeps_the_hr_change_it_waited_for(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let file = [["Synthetic Two", "S-2", "REGULAR", "ON_LEAVE"]];
    let run = staged(&i, &file).await;
    let digest = i.dry_run(run, decisions()).await.dry_run_digest;
    i.apply(run, &digest).await.unwrap();
    // As an apply that committed its people and stopped before it settled them.
    sqlx::raw_sql(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         DELETE FROM import_run_effects WHERE effect = 'setup_leave'; \
         DELETE FROM employee_lifecycle_events WHERE event_type = 'LEAVE_OF_ABSENCE'; \
         UPDATE employees SET employment_status = 'ACTIVE'; \
         UPDATE data_import_runs SET rollback_ledger_complete = false, apply_job = NULL, \
           apply_heartbeat_at = NULL; COMMIT",
    )
    .execute(&i.owner)
    .await
    .unwrap();
    let mut change = i.owner.begin().await.unwrap();
    sqlx::query("UPDATE employees SET org_unit = 'Assembly'")
        .execute(change.as_mut())
        .await
        .unwrap();
    let settled = overlap(&i.owner, change, ready(()), Box::pin(i.apply(run, &digest))).await;
    settled.second.unwrap();
    assert!(!settled.meanwhile, "the settle did not wait for the change");
    let person: (Option<String>, String) =
        sqlx::query_as("SELECT org_unit, employment_status FROM employees WHERE org_id = $1")
            .bind(i.org())
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert_eq!(person, (Some("Assembly".into()), "ON_LEAVE".into()));
}
