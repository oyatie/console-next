// SPDX-License-Identifier: LicenseRef-Proprietary
//! A new person's mobile phone without an employment type: kept as the
//! person's phone fact (no employment profile needed), read back once a later
//! file gives the type, and gone with the person when the run is rolled back.

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::import::rollback::RollbackRequest;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, decisions, importer, table};

const HEADER: &[&str] = &[
    "Employee Number",
    "Employee Name",
    "Hire Date",
    "Employment Type",
    "mobile",
];

/// Previews, dry-runs and applies one file; returns the run.
pub(super) async fn applied(i: &Importer, kind: &str) -> Uuid {
    let rows = [
        HEADER,
        &["E-1", "Untyped Person", "2024-03-04", kind, "010-1234-5678"],
    ];
    let run = i
        .preview(
            "roster.xlsx",
            &[table("Roster", 0, &rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    if kind.is_empty() {
        assert_eq!(plan.employment_type_empty_rows, 1);
        assert_eq!(
            plan.phone_unstored_rows, 0,
            "a new person's phone is stored"
        );
        assert!(
            plan.review
                .items
                .iter()
                .all(|i| i.reason != "phone_unstored")
        );
    }
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

/// The phone as every reader reads it: the person's fact, else the profile's.
pub(super) async fn phone(i: &Importer, employee: Uuid) -> Option<String> {
    sqlx::query_scalar(
        "SELECT CASE WHEN console_employee_facts(e.org_id, e.id) ? 'phone' \
                THEN console_employee_facts(e.org_id, e.id)->>'phone' ELSE p.phone_e164 END \
         FROM employees e LEFT JOIN employee_employment_profiles p \
           ON p.org_id = e.org_id AND p.employee_id = e.id \
         WHERE e.org_id = $1 AND e.id = $2",
    )
    .bind(i.org())
    .bind(employee)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_new_persons_phone_is_kept_without_an_employment_type(pool: PgPool) {
    let i = importer(pool).await;
    applied(&i, "").await;
    let (kim, _, _) = i.person("Untyped Person").await;
    assert_eq!(
        i.count("SELECT count(*) FROM employee_employment_profiles WHERE org_id = $1")
            .await,
        0,
        "no profile without a type"
    );
    assert_eq!(phone(&i, kim).await.as_deref(), Some("+821012345678"));
    assert_eq!(
        i.count("SELECT count(*) FROM data_import_row_phones WHERE org_id = $1")
            .await,
        0,
        "staged phones are gone once stored"
    );

    // A later file gives the type: the profile is made and the phone still reads back.
    applied(&i, "REGULAR").await;
    assert_eq!(
        i.count("SELECT count(*) FROM employee_employment_profiles WHERE org_id = $1")
            .await,
        1
    );
    assert_eq!(phone(&i, kim).await.as_deref(), Some("+821012345678"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rollback_takes_the_phone_kept_without_a_type(pool: PgPool) {
    let i = importer(pool).await;
    let run = applied(&i, "").await;
    let (kim, _, _) = i.person("Untyped Person").await;
    assert_eq!(phone(&i, kim).await.as_deref(), Some("+821012345678"));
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
    assert_eq!(
        i.count(
            "SELECT count(*) FROM person_revisions WHERE org_id = $1 \
             AND attributes->>'phone' IS NOT NULL"
        )
        .await,
        0,
        "no revision keeps the phone"
    );
}
