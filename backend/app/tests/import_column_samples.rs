// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use axum::body::{Body, to_bytes};
use http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

#[allow(dead_code)]
#[path = "emp_ui_routes/harness.rs"]
mod harness;

#[allow(dead_code)]
#[path = "../../crates/hr/adapter-postgres/tests/support/synthetic_identity.rs"]
mod synthetic_identity;

fn multipart_preview_body(boundary: &str, mapping: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"mapping\"\r\n\r\n{mapping}\r\n"
        )
        .into_bytes(),
    );
    body.extend(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"roster.xlsx\"\r\nContent-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\r\n\r\n"
        )
        .into_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    body
}

/// The column editor's sample values come back in the preview response only:
/// a registration number (in any column), a phone and a restricted column are
/// masked there, ordinary text is shown as typed, and none of it is stored.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn preview_masks_column_samples_and_never_stores_them(pool: PgPool) {
    use console_hr_domain::import::classification::employee_import_field_for_target;
    let rrn = synthetic_identity::synthetic_rrn("Kim HTTP");
    let headers = [
        employee_import_field_for_target("name").unwrap().aliases[0],
        employee_import_field_for_target("phone").unwrap().aliases[0],
        "account_no",
        "Notes",
        "Shift",
    ];
    let rows = [
        [
            "Kim HTTP",
            "010-8888-7777",
            "999-111-222333",
            rrn.as_str(),
            "Night",
        ],
        ["Lee HTTP", "", "", "see file", "Day"],
    ];
    let mut book = umya_spreadsheet::new_file();
    let sheet = book.sheet_by_name_mut("Sheet1").unwrap();
    for (col, val) in headers.iter().enumerate() {
        sheet.cell_mut((col as u32 + 1, 1)).set_value(*val);
    }
    for (r, row) in rows.iter().enumerate() {
        for (col, val) in row.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            sheet
                .cell_mut((col as u32 + 1, r as u32 + 2))
                .set_value(*val);
        }
    }
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes).unwrap();

    let org = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Import Samples')")
        .bind(org)
        .bind(format!("samples-{}", &org.simple().to_string()[..12]))
        .execute(&pool)
        .await
        .unwrap();
    let keys = harness::keys();
    let actor = harness::user(&pool, org, "SUPER_ADMIN").await;
    let token = harness::token(&pool, &keys, org, actor, "SUPER_ADMIN").await;
    let app = harness::router(&pool, &keys).await;
    let boundary = "m4samplesboundary";
    let body = multipart_preview_body(boundary, "{}", &bytes);
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/employees/import/preview")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header("Idempotency-Key", Uuid::new_v4().to_string())
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let raw = String::from_utf8(
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let digits: String = rrn.chars().filter(char::is_ascii_digit).collect();
    for clear in [
        "010-8888-7777",
        "01088887777",
        "999-111-222333",
        &rrn,
        &digits,
    ] {
        assert!(
            !raw.contains(clear),
            "a restricted value is in the response"
        );
    }
    let preview: Value = serde_json::from_str(&raw).unwrap();
    let sheet = &preview["sheets"][0];
    assert_eq!(sheet["sample_rows"], json!([2, 3]));
    let samples: Vec<Value> = sheet["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["samples"].clone())
        .collect();
    assert_eq!(
        samples,
        vec![
            json!(["Kim HTTP", "Lee HTTP"]),
            json!(["010-••••-7777", null]),
            json!(["••••", null]),
            json!(["••••••-•••••••", "see file"]),
            json!(["Night", "Day"]),
        ]
    );

    let stored: String =
        sqlx::query_scalar("SELECT mapping_profile::text FROM data_import_runs WHERE org_id = $1")
            .bind(org)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!stored.contains("samples") && !stored.contains("sample_rows"));
    assert!(!stored.contains("Night") && !stored.contains("see file"));
}
