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

use crate::harness::{decisions, importer, table};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_step_up_number_replaces_a_file_arc_that_fails_its_check_digit(pool: PgPool) {
    let i = importer(pool.clone()).await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    let mut key = SoftKey::enroll(&pool, i.f.principal.org_id, i.f.principal.user_id).await;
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

    let binding = import_row_identifier_binding(run, &source_key);
    let start = passkey_service()
        .start_mobile_step_up(&pool, *i.f.principal.user_id.as_uuid(), binding.clone())
        .await
        .unwrap();
    let mut challenge = serde_json::to_value(start.challenge).unwrap();
    challenge["publicKey"]["allowCredentials"] =
        json!([{"type": "public-key", "id": key.credential_id()}]);
    let req: ImportRowIdentifierRequest = serde_json::from_value(json!({
        "rrn": "900303-5000013",
        "step_up": {
            "binding": binding,
            "assertion": { "ceremony_id": start.ceremony_id, "credential": key.assert(&challenge).unwrap() }
        }
    }))
    .unwrap();
    let recorded =
        i.f.hr
            .record_import_row_identifier(
                i.f.principal.clone(),
                run,
                source_key,
                req,
                Some(&crate::harness::MirrorVault),
                Some(&passkey_service()),
            )
            .await
            .unwrap();
    assert_eq!(recorded.id_type, "ARC");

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
