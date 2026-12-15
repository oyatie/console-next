// SPDX-License-Identifier: LicenseRef-Proprietary
//! A foreign registration number whose check digit fails in the file, entered again under
//! step-up, is the number the dry run plans and the apply writes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_hr_adapter_postgres::import::row_identifier::{
    ImportRowIdentifierRequest, import_row_identifier_binding,
};
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, decisions, importer, table};

/// An importer who may record numbers, and the passkey they step up with.
async fn step_up_importer(pool: &PgPool) -> (Importer, SoftKey) {
    let i = importer(pool.clone()).await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    let key = SoftKey::enroll(pool, i.f.principal.org_id, i.f.principal.user_id).await;
    (i, key)
}

/// Records `rrn` on the row under step-up, as the side panel does; returns the recorded type.
async fn record(
    i: &Importer,
    pool: &PgPool,
    key: &mut SoftKey,
    run: Uuid,
    row: &str,
    rrn: &str,
) -> String {
    let binding = import_row_identifier_binding(run, row);
    let start = passkey_service()
        .start_mobile_step_up(pool, *i.f.principal.user_id.as_uuid(), binding.clone())
        .await
        .unwrap();
    let mut challenge = serde_json::to_value(start.challenge).unwrap();
    challenge["publicKey"]["allowCredentials"] =
        json!([{"type": "public-key", "id": key.credential_id()}]);
    let req: ImportRowIdentifierRequest = serde_json::from_value(json!({
        "rrn": rrn,
        "step_up": {
            "binding": binding,
            "assertion": { "ceremony_id": start.ceremony_id, "credential": key.assert(&challenge).unwrap() }
        }
    }))
    .unwrap();
    i.f.hr
        .record_import_row_identifier(
            i.f.principal.clone(),
            run,
            row.to_owned(),
            req,
            Some(&crate::harness::MirrorVault),
            Some(&passkey_service()),
        )
        .await
        .unwrap()
        .id_type
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_step_up_number_replaces_a_file_arc_that_fails_its_check_digit(pool: PgPool) {
    let (i, mut key) = step_up_importer(&pool).await;
    let run = i
        .preview(
            "arc-check-digit.xlsx",
            &[table(
                "Sheet1",
                0,
                &[
                    &["employee_number", "name", "rrn", "hire_date"],
                    // An ARC whose check digit should be 3.
                    &["ARC-1", "Foreign Worker", "900303-5000014", "2024-01-02"],
                ],
            )],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let before = i.dry_run(run, decisions()).await;
    assert_eq!(before.rows[0].refusal_code, Some("rrn_mod11_invalid"));
    let source_key = before.rows[0].source_key.clone();
    let recorded = record(&i, &pool, &mut key, run, &source_key, "900303-5000013").await;
    assert_eq!(recorded, "ARC");

    let dry = i.dry_run(run, decisions()).await;
    assert_eq!(dry.review.blocking, 0, "{:?}", dry.review.items);
    assert!(
        !dry.review
            .items
            .iter()
            .any(|item| item.reason == "rrn_mod11_invalid"),
        "{:?}",
        dry.review.items
    );
    assert_eq!(dry.rows[0].refusal_code, None, "{:?}", dry.rows[0]);
    assert_eq!(dry.rows[0].outcome, "insert");
    assert_eq!(
        dry.rows[0].new_person.as_ref().unwrap().id_type.as_deref(),
        Some("ARC")
    );
    i.apply(run, &dry.dry_run_digest).await.unwrap();

    // The test vault keeps the digits reversed: the stored number is the one entered under step-up.
    let ciphertext: Vec<u8> = sqlx::query_scalar(
        "SELECT r.ciphertext FROM employee_rrn r JOIN employees e ON e.id = r.employee_id \
         WHERE e.org_id = $1 AND e.employee_number = 'ARC-1'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let digits: Vec<u8> = ciphertext.iter().take(13).rev().copied().collect();
    assert_eq!(digits, b"9003035000013");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_step_up_number_states_the_sex_unless_the_file_has_a_sex_cell(pool: PgPool) {
    let (i, mut key) = step_up_importer(&pool).await;
    let run = i
        .preview(
            "arc-sex.xlsx",
            &[table(
                "Sheet1",
                0,
                &[
                    &["employee_number", "name", "rrn", "hire_date", "sex"],
                    // Every file number states a man (7th digit 5) and fails its check digit.
                    &["ARC-1", "No Sex Cell", "900303-5000014", "2024-01-02", ""],
                    &["ARC-2", "Sex Cell", "900303-5000029", "2024-01-02", "MALE"],
                    &[
                        "ARC-3",
                        "Unreadable Sex Cell",
                        "900303-5000034",
                        "2024-01-02",
                        "X",
                    ],
                ],
            )],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let before = i.dry_run(run, decisions()).await;
    // The corrected numbers state a woman (7th digit 6).
    for (row, rrn) in before
        .rows
        .iter()
        .zip(["900303-6000015", "900303-6000021", "900303-6000036"])
    {
        assert_eq!(row.refusal_code, Some("rrn_mod11_invalid"), "{row:?}");
        record(&i, &pool, &mut key, run, &row.source_key, rrn).await;
    }

    let dry = i.dry_run(run, decisions()).await;
    let sexes: Vec<_> = dry
        .rows
        .iter()
        .map(|row| row.new_person.as_ref().and_then(|p| p.sex.as_deref()))
        .collect();
    assert_eq!(
        sexes,
        [Some("FEMALE"), Some("MALE"), Some("FEMALE")],
        "{:?}",
        dry.rows
    );
    i.apply(run, &dry.dry_run_digest).await.unwrap();

    let stored: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT e.employee_number, f.sex FROM employees e \
         JOIN employee_register_facts f ON f.employee_id = e.id \
         WHERE e.org_id = $1 AND e.employee_number LIKE 'ARC-%' ORDER BY 1",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(
        stored,
        [
            ("ARC-1".to_owned(), Some("FEMALE".to_owned())),
            ("ARC-2".to_owned(), Some("MALE".to_owned())),
            ("ARC-3".to_owned(), Some("FEMALE".to_owned())),
        ]
    );
}
