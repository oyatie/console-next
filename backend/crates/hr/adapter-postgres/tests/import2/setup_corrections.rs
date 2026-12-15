// SPDX-License-Identifier: LicenseRef-Proprietary
//! Before go-live a re-uploaded form whose name and hire date differ corrects the person through
//! the correction path (ledgered with the run), and the run's rollback restores both. Every number
//! here is made up.

use console_hr_adapter_postgres::import::rollback::RollbackRequest;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, decisions, importer, table};

const HEADERS: [&str; 4] = ["employee_number", "name", "rrn", "hire_date"];

async fn head(i: &Importer) -> (String, Option<String>) {
    sqlx::query_as("SELECT name, hire_date FROM employees WHERE org_id = $1")
        .bind(i.org())
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_form_renames_and_redates_in_setup_and_rolls_back(pool: PgPool) {
    let mut i = importer(pool).await;
    i.add_identity = false;
    let rrn = synthetic_rrn("kim");
    let first = table(
        "Roster",
        0,
        &[&HEADERS, &["S-1", "Kim Il", &rrn, "2024-03-04"]],
    );
    assert_eq!(
        i.load("roster.xlsx", &[first], decisions()).await.inserted,
        1
    );
    let fixed = table(
        "Roster",
        0,
        &[&HEADERS, &["S-1", "Kim Ilsu", &rrn, "2019-07-08"]],
    );
    let run = (i
        .preview("fixed.xlsx", &[fixed], &WorkbookMappingRequest::default())
        .await)
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let diff: Vec<_> = (plan.rows[0].diff.iter())
        .map(|c| (c.field, c.to.as_str()))
        .collect();
    assert_eq!(
        (plan.rows[0].outcome, plan.review.blocking),
        ("update", 0),
        "{:?}",
        plan.rows[0]
    );
    assert_eq!(diff, [("name", "Kim Ilsu"), ("hire_date", "2019-07-08")]);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        head(&i).await,
        ("Kim Ilsu".into(), Some("2019-07-08".into()))
    );
    let ledgered = i
        .count(&format!(
            "SELECT count(*) FROM employee_corrections WHERE org_id = $1 AND import_run_id = '{run}' \
             AND field IN ('name', 'hire_date')"
        ))
        .await;
    assert_eq!(
        ledgered, 2,
        "one ledger row per corrected field, tied to the run"
    );
    let preview =
        (i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await)
            .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let request = RollbackRequest {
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
    (i.f.hr
        .rollback_import(i.f.principal.clone(), run, request, None, solo)
        .await)
        .unwrap();
    assert_eq!(head(&i).await, ("Kim Il".into(), Some("2024-03-04".into())));
}
