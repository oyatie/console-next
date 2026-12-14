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
            json!(["••••", null]),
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

fn workbook(headers: &[&str], rows: &[&[&str]]) -> Vec<u8> {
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
    bytes
}

/// A tenant with a super admin: its router, bearer token and id.
async fn tenant(pool: &PgPool, slug: &str) -> (axum::Router, String, Uuid) {
    let org = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Import Samples')")
        .bind(org)
        .bind(format!("{slug}-{}", &org.simple().to_string()[..12]))
        .execute(pool)
        .await
        .unwrap();
    let keys = harness::keys();
    let actor = harness::user(pool, org, "SUPER_ADMIN").await;
    let token = harness::token(pool, &keys, org, actor, "SUPER_ADMIN").await;
    (harness::router(pool, &keys).await, token, org)
}

async fn preview(app: &axum::Router, token: &str, key: &str, bytes: &[u8]) -> (StatusCode, String) {
    let boundary = "m4samplesboundary";
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/employees/import/preview")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header("Idempotency-Key", key)
                .body(Body::from(multipart_preview_body(boundary, "{}", bytes)))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// The samples are served once. The stored command outcome keeps none, no table the request
/// wrote holds an unmapped column's text, and a replay with the same key serves none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn column_samples_are_never_kept_or_replayed(pool: PgPool) {
    use console_hr_domain::import::classification::employee_import_field_for_target;
    let remark = "Synthetic remark kept nowhere";
    let name = employee_import_field_for_target("name").unwrap().aliases[0];
    let bytes = workbook(
        &[name, "Remarks"],
        &[&["Kim Kept", remark], &["Lee Kept", ""]],
    );
    let (app, token, org) = tenant(&pool, "kept").await;
    let key = Uuid::new_v4().to_string();
    let (status, first) = preview(&app, &token, &key, &bytes).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert!(first.contains(remark), "the operator sees the sample");

    let result: Value = sqlx::query_scalar(
        "SELECT result FROM command_outcomes WHERE org_id = $1 AND command LIKE 'POST /api/v1/employees/import/preview%'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(result["sample_rows"], json!([]));
    assert!(result["sheets"].as_array().unwrap().iter().all(|sheet| {
        sheet.get("sample_rows").is_none()
            && sheet["columns"]
                .as_array()
                .is_none_or(|columns| columns.iter().all(|c| c.get("samples").is_none()))
    }));
    assert_kept_nowhere(&pool, remark).await;

    // The kept answer holds no samples, so a replay, served or refused as applied, shows none.
    let (status, replay) = preview(&app, &token, &key, &bytes).await;
    assert!(
        matches!(status, StatusCode::OK | StatusCode::CONFLICT),
        "{status} {replay}"
    );
    assert!(
        !replay.contains(remark) && !replay.contains("\"samples\""),
        "a replay serves samples"
    );
}

/// No base table holds `text` anywhere in a row.
async fn assert_kept_nowhere(pool: &PgPool, text: &str) {
    let tables: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_schema, table_name FROM information_schema.tables \
         WHERE table_type = 'BASE TABLE' AND table_schema NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    for (schema, table) in tables {
        let sql = format!(
            "SELECT count(*) FROM \"{schema}\".\"{table}\" t WHERE t::text LIKE '%' || $1 || '%'"
        );
        let kept: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(text)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(kept, 0, "{schema}.{table} keeps the preview's cell text");
    }
}

/// A sheet without a header it recognises offers its likely header rows, cells and all, in the
/// response only: the stored command outcome, every table and a replay hold none of them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn header_candidates_are_never_kept_or_replayed(pool: PgPool) {
    let cell = "Park Candidate";
    let bytes = workbook(&[cell, "Night"], &[&["Choi Candidate", "Day"]]);
    let (app, token, org) = tenant(&pool, "candidates").await;
    let key = Uuid::new_v4().to_string();
    let (status, first) = preview(&app, &token, &key, &bytes).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let shown: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(shown["sheets"][0]["status"], "needs_mapping", "{first}");
    assert!(
        shown["sheets"][0]["header_candidates"]
            .to_string()
            .contains(cell),
        "the operator sees the candidate rows: {first}"
    );

    let result: Value = sqlx::query_scalar(
        "SELECT result FROM command_outcomes WHERE org_id = $1 AND command LIKE 'POST /api/v1/employees/import/preview%'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        result["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .all(|sheet| sheet.get("header_candidates").is_none()),
        "{result}"
    );
    assert_kept_nowhere(&pool, cell).await;

    let (status, replay) = preview(&app, &token, &key, &bytes).await;
    assert!(
        matches!(status, StatusCode::OK | StatusCode::CONFLICT),
        "{status} {replay}"
    );
    assert!(
        !replay.contains(cell) && !replay.contains("\"header_candidates\""),
        "a replay serves header candidates"
    );
}
