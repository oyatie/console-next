//! The employee number identifies, and so does a registration number one person
//! on file holds; contradictions block import.

use console_hr_domain::import::classification::employee_import_field_for_target;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::{decisions, importer, table};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn import_writer_rechecks_blind_index_claims_after_planning(pool: PgPool) {
    let i = importer(pool).await;
    i.load(
        "claimed.xlsx",
        &[table(
            "명부",
            0,
            &[
                &[
                    "employee_number",
                    "name",
                    "rrn",
                    "hire_date",
                    "id_type",
                    "employment_status",
                ],
                &["1001", "김가", "900101-1234567", "2024-01-02", "", ""],
                // On file without a number: a pending hire whose number is not issued yet.
                &["1002", "김나", "", "2099-01-02", "NOT_ISSUED", "PRE_HIRE"],
            ],
        )],
        decisions(),
    )
    .await;
    let (other, _, _) = i.person("김나").await;
    let run = i
        .preview(
            "staged.xlsx",
            &[table(
                "명부",
                0,
                &[
                    &["사번", "성명", "주민등록번호", "입사일"],
                    &["1002", "김나", "900101-1234567", "2024-01-02"],
                ],
            )],
            &Default::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let people = std::collections::BTreeMap::from([(plan.rows[0].source_key.clone(), other)]);
    let org = i.f.principal.org_id;
    let actor = *i.f.principal.user_id.as_uuid();
    let error = console_platform_db::with_org_conn::<_, _, console_hr_adapter_postgres::HrError>(
        &i.f.rt,
        org,
        move |tx| {
            Box::pin(async move {
                console_hr_adapter_postgres::import::identities::record(
                    tx,
                    *org.as_uuid(),
                    actor,
                    run,
                    &people,
                    Some(&crate::harness::MirrorVault),
                )
                .await
            })
        },
    )
    .await
    .unwrap_err();
    assert_eq!((error.status.as_u16(), error.code), (409, "rrn_in_use"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_file_finds_a_person_by_rrn_and_questions_contradictions(pool: PgPool) {
    let i = importer(pool).await;
    let header: &[&str] = &["사번", "성명", "주민번호", "입사일"];
    let first: &[&str] = &["1001", "김가", "900101-1234567", "2024-03-04"];
    let first = table("명부", 0, &[header, first]);
    i.load("first.xlsx", &[first], decisions()).await;
    let (kim, _, _) = i.person("김가").await;
    let rrn: &[&str] = &["", "김가", "9001011234567", "2024-03-04"];
    let wrong: &[&str] = &["1001", "김가", "900202-1234568", "2024-03-04"];
    let second = table("명부", 0, &[header, rrn, wrong]);
    let run = i
        .preview("second.xlsx", &[second], &Default::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    // The number alone is that person: no question.
    assert_eq!(
        (
            plan.rows[0].matched_by,
            plan.rows[0].employee_id,
            plan.rows[0].outcome
        ),
        (Some("rrn"), Some(kim), "unchanged")
    );
    assert!(plan.rows[0].candidates.is_empty());
    // The person's employee number with another number is a contradiction for a person to settle.
    assert_eq!(
        (plan.rows[1].refusal_code, plan.rows[1].refusal_field),
        (Some("identity_mismatch"), Some("rrn"))
    );
    let items = plan.review.items;
    let item = items
        .iter()
        .find(|item| item.reason == "identity_mismatch")
        .unwrap();
    assert!(item.blocking);
    assert_eq!(item.cell.as_deref(), Some("C3"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn import_writer_refuses_intra_batch_duplicate_rrn_across_two_employees(pool: PgPool) {
    let i = importer(pool).await;
    i.load(
        "seed.xlsx",
        &[table(
            "Sheet1",
            0,
            &[
                &["employee_number", "name", "hire_date"],
                &["1001", "Kim Ga", "2024-01-02"],
                &["1002", "Kim Na", "2024-01-02"],
            ],
        )],
        decisions(),
    )
    .await;
    let emp_a = i.person("Kim Ga").await.0;
    let emp_b = i.person("Kim Na").await.0;
    let run = i
        .preview(
            "dup-rrn.xlsx",
            &[table(
                "Sheet1",
                0,
                &[
                    &["employee_number", "name", "rrn", "hire_date"],
                    &["1001", "Kim Ga", "900101-1234567", "2024-01-02"],
                    &["1002", "Kim Na", "900101-1234567", "2024-01-02"],
                ],
            )],
            &Default::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let people = std::collections::BTreeMap::from([
        (plan.rows[0].source_key.clone(), emp_a),
        (plan.rows[1].source_key.clone(), emp_b),
    ]);
    let org = i.f.principal.org_id;
    let actor = *i.f.principal.user_id.as_uuid();
    let error = console_platform_db::with_org_conn::<_, _, console_hr_adapter_postgres::HrError>(
        &i.f.rt,
        org,
        move |tx| {
            Box::pin(async move {
                console_hr_adapter_postgres::import::identities::record(
                    tx,
                    *org.as_uuid(),
                    actor,
                    run,
                    &people,
                    Some(&crate::harness::MirrorVault),
                )
                .await
            })
        },
    )
    .await
    .unwrap_err();
    assert_eq!((error.status.as_u16(), error.code), (409, "rrn_in_use"));
}

/// A foreign resident's number under any registration header, the foreigner ones included,
/// is a foreigner registration: its seventh digit decides, with no identity type column.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_foreign_number_under_any_registration_header_is_a_foreigner_registration(pool: PgPool) {
    let i = importer(pool).await;
    let aliases = &employee_import_field_for_target("rrn").unwrap().aliases;
    assert!(aliases.contains(&"Alien Registration No."), "{aliases:?}");
    for header in aliases {
        let run = i
            .preview(
                "foreign.xlsx",
                &[table(
                    "Sheet1",
                    0,
                    &[
                        &["employee_number", "name", "hire_date", header],
                        &["F-1", "Park Foreign", "2025-02-01", "900101-5000014"],
                    ],
                )],
                &WorkbookMappingRequest::default(),
            )
            .await
            .unwrap()
            .run_id;
        let plan = i.dry_run(run, decisions()).await;
        let person = plan.rows[0].new_person.as_ref();
        assert_eq!(
            person.and_then(|p| p.id_type.as_deref()),
            Some("ARC"),
            "{header}: {:?}",
            plan.rows[0]
        );
    }
}

/// A `YY.MM.DD` hire date imports with no base given: it reads against the upload day, and the
/// plan holds the four-digit day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_two_digit_year_hire_date_imports_with_no_base_given(pool: PgPool) {
    let i = importer(pool).await;
    let run = i
        .preview(
            "short-years.xlsx",
            &[table(
                "Sheet1",
                0,
                &[
                    &["employee_number", "name", "hire_date", "rrn"],
                    &["Y-1", "Park Short", "24.03.04", "900101-5000014"],
                ],
            )],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let row = &plan.rows[0];
    assert_eq!(row.refusal_code, None, "{row:?}");
    assert_eq!(
        row.new_person.as_ref().and_then(|p| p.hire_date.as_deref()),
        Some("2024-03-04"),
        "{row:?}"
    );
}
