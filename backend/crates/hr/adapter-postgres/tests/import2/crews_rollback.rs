// SPDX-License-Identifier: LicenseRef-Proprietary
//! Rolling back an import leaves the crews it assigned: the people it made
//! are voided, and crew work is never undone by the HR rollback.

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::import::rollback::RollbackRequest;
use sqlx::PgPool;

use crate::crews_grant::applied;
use crate::file_place::set_up;
use crate::harness::importer;

const SITE: &str = "Synthetic Site";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rollback_after_crews_are_assigned_keeps_the_crews(pool: PgPool) {
    let i = importer(pool).await;
    set_up(&i, SITE).await;
    let run = applied(
        &i,
        "undo-crews.xlsx",
        &[
            &["Employee Name", "Hire Date", "Workplace", "Crew"],
            &["Avery Stone", "2024-03-04", SITE, "Day Crew"],
        ],
    )
    .await;
    let done =
        i.f.hr
            .import_crews(
                i.f.principal.clone(),
                run,
                Some("import-crews-key-0004".into()),
            )
            .await
            .unwrap();
    assert_eq!(done.crews.iter().map(|c| c.joined).sum::<usize>(), 1);

    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await
            .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let request = RollbackRequest {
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
    let result =
        i.f.hr
            .rollback_import(i.f.principal.clone(), run, request, None, solo)
            .await
            .unwrap();
    assert_eq!(result.status, "ROLLED_BACK");
    let left: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM attendance_crews WHERE org_id = $1), \
                (SELECT count(*) FROM attendance_crew_members m JOIN employees e \
                   ON e.org_id = m.org_id AND e.id = m.employee_id \
                 WHERE m.org_id = $1 AND e.employment_status = 'VOIDED')",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(
        left,
        (1, 1),
        "the crew and the voided person's membership stay"
    );
}
