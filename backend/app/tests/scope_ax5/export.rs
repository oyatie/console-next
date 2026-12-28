// SPDX-License-Identifier: LicenseRef-Proprietary
//! The employee CSV export keeps to the reader's grants: its rows are the
//! export reach, and the register layout also the edit reach.
use console_hr_adapter_postgres::file_passkey::file_binding;
use console_kernel_core::OrgId;
use console_platform_test_support::soft_passkey::SoftKey;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::{self, Ctx};
use crate::world::world;

async fn csv(ctx: &Ctx, uri: &str) -> (StatusCode, String) {
    csv_with(ctx, uri, None).await
}

async fn csv_with(ctx: &Ctx, uri: &str, passkey: Option<&Value>) -> (StatusCode, String) {
    use axum::body::{Body, to_bytes};
    use tower::ServiceExt;
    let mut request = http::Request::get(uri)
        .header(http::header::AUTHORIZATION, format!("Bearer {}", ctx.token));
    if let Some(passkey) = passkey {
        request = request.header("X-Passkey-Assertion", passkey.to_string());
    }
    let request = request.body(Body::empty()).unwrap();
    let response = ctx.service.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Why the downloads that were not given were refused, as the access log has it.
async fn refusals(pool: &PgPool, org: uuid::Uuid, action: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT after_snap->>'code' FROM audit_events WHERE org_id = $1 AND action = $2 ORDER BY 1",
    )
    .bind(org)
    .bind(action)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The employee numbers in one CSV export, in file order.
async fn exported_numbers(ctx: &Ctx, layout: &str, passkey: Option<&Value>) -> Vec<String> {
    let uri =
        format!("/api/v1/employees/export.csv?layout={layout}&export_purpose=INTERNAL_REVIEW");
    let (status, body) = csv_with(ctx, &uri, passkey).await;
    assert_eq!(status, StatusCode::OK, "{layout}: {body}");
    let column = if layout == "register" { 0 } else { 1 };
    body.trim_end()
        .split("\r\n")
        .skip(1)
        .map(|row| row.split(',').nth(column).unwrap().to_owned())
        .collect()
}

/// The register layout carries columns only an editor reads, so its rows are
/// the people the reader both exports and edits, whatever the export reach.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_register_export_stays_within_the_edit_scope(pool: PgPool) {
    let mut w = world(pool).await;
    let export = w
        .role(
            "Register download",
            json!([{ "domain": "hr_basic", "levels": ["export"] }]),
        )
        .await;
    let edit = w
        .role(
            "Personnel edit",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    let user = support::add_user(&w.pool, w.org, &[]).await;
    let dept = w.dept_x.clone();
    w.grant(user, &export, "TENANT", None).await;
    w.grant(user, &edit, "DEPARTMENT", Some(&dept)).await;
    let reader = support::ctx(&w.pool, w.org, user, &[], None).await;

    let mut standard = exported_numbers(&reader, "standard", None).await;
    standard.sort();
    assert_eq!(
        standard,
        ["A-001", "A-002", "B-001"],
        "export reaches the tenant"
    );
    let uri = "/api/v1/employees/export.csv?layout=register&export_purpose=INTERNAL_REVIEW";
    let (status, body) = csv(&reader, uri).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.contains("step_up_required"), "{body}");
    let mut key = SoftKey::enroll(&w.pool, OrgId::from_uuid(w.org), user).await;
    let file = ["employees/export", "register", "INTERNAL_REVIEW"];
    let passkey = key.step_up_for(&w.pool, user, file_binding(&file)).await;
    assert_eq!(
        exported_numbers(&reader, "register", Some(&passkey)).await,
        ["A-001"]
    );
}

/// The list's own file keeps everybody the reader exports; what only an editor reads is masked for
/// the others, and a reader who edits nobody cannot choose it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_personal_column_is_clear_only_where_the_reader_edits(pool: PgPool) {
    let mut w = world(pool).await;
    let export = w
        .role(
            "List download",
            json!([{ "domain": "hr_basic", "levels": ["export"] }]),
        )
        .await;
    let edit = w
        .role(
            "Personnel edit",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    sqlx::query("UPDATE employees SET birth_date = '1990-02-03' WHERE org_id = $1")
        .bind(w.org)
        .execute(&w.pool)
        .await
        .unwrap();
    let user = support::add_user(&w.pool, w.org, &[]).await;
    let dept = w.dept_x.clone();
    w.grant(user, &export, "TENANT", None).await;
    let reader = support::ctx(&w.pool, w.org, user, &[], None).await;
    let uri = "/api/v1/employees/export.csv?export_purpose=INTERNAL_REVIEW&sort=employee_number\
               &columns=employee_number,birth_date";
    let (status, body) = csv(&reader, uri).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    w.grant(user, &edit, "DEPARTMENT", Some(&dept)).await;
    let reader = support::ctx(&w.pool, w.org, user, &[], None).await;
    let mut key = SoftKey::enroll(&w.pool, OrgId::from_uuid(w.org), user).await;
    let file = [
        "employees/export",
        "employee_number,birth_date",
        "INTERNAL_REVIEW",
    ];
    let other = [
        "employees/export",
        "employee_number,phone",
        "INTERNAL_REVIEW",
    ];
    let elsewhere = key.step_up_for(&w.pool, user, file_binding(&other)).await;
    let logs = support::count(&w.pool, "excel_export_logs", w.org).await;
    for (passkey, code) in [
        (None, "step_up_required"),
        (Some(&elsewhere), "passkey_step_up_failed"),
    ] {
        let (status, body) = csv_with(&reader, uri, passkey).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert!(body.contains(code), "{code}: {body}");
    }
    let after = support::count(&w.pool, "excel_export_logs", w.org).await;
    assert_eq!(after, logs, "a refused file was recorded as taken");
    assert_eq!(
        refusals(&w.pool, w.org, "employee.export_refused").await,
        ["passkey_step_up_failed", "step_up_required"]
    );
    let passkey = key.step_up_for(&w.pool, user, file_binding(&file)).await;
    let (status, body) = csv_with(&reader, uri, Some(&passkey)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (again, _) = csv_with(&reader, uri, Some(&passkey)).await;
    assert_eq!(
        again,
        StatusCode::UNAUTHORIZED,
        "one passkey opened two files"
    );
    let recorded: Vec<bool> = sqlx::query_scalar(
        "SELECT (after_snap->>'passkey_verified')::bool FROM audit_events \
         WHERE org_id = $1 AND action = 'employee.export'",
    )
    .bind(w.org)
    .fetch_all(&w.pool)
    .await
    .unwrap();
    assert_eq!(recorded, [true]);
    assert_eq!(
        body.trim_end().split("\r\n").skip(1).collect::<Vec<_>>(),
        [
            "A-001,1990-02-03",
            "A-002,\u{2022}\u{2022}\u{2022}\u{2022}-\u{2022}\u{2022}-\u{2022}\u{2022}",
            "B-001,\u{2022}\u{2022}\u{2022}\u{2022}-\u{2022}\u{2022}-\u{2022}\u{2022}"
        ]
    );
}

/// The list shows a team leader the team and not the department above; neither does the file.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_file_names_no_department_above_the_readers_own(pool: PgPool) {
    let mut w = world(pool).await;
    let (x, y) = (w.dept_x.clone(), w.dept_y.clone());
    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE org_unit_revisions SET attributes = attributes || \
         jsonb_build_object('name', CASE org_unit_id WHEN $1::uuid THEN 'Team' ELSE 'Above' END, \
         'parent_id', CASE org_unit_id WHEN $1::uuid THEN $2::text ELSE attributes->>'parent_id' END) \
         WHERE org_unit_id IN ($1::uuid, $2::uuid)",
    )
    .bind(&x)
    .bind(&y)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let role = w
        .role(
            "List download",
            json!([{ "domain": "hr_basic", "levels": ["export"] }]),
        )
        .await;
    let uri = "/api/v1/employees/export.csv?export_purpose=INTERNAL_REVIEW&sort=employee_number\
               &columns=employee_number,org_unit";
    let mut teams = Vec::new();
    for (scope, at) in [("TENANT", None), ("DEPARTMENT", Some(&x))] {
        let user = support::add_user(&w.pool, w.org, &[]).await;
        w.grant(user, &role, scope, at.map(String::as_str)).await;
        let reader = support::ctx(&w.pool, w.org, user, &[], None).await;
        let (status, body) = csv(&reader, uri).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        teams.push(body.split("\r\n").nth(1).unwrap().to_owned());
    }
    assert_eq!(teams, ["A-001,Above > Team", "A-001,Team"]);
}

/// The section sheet is a download of the whole tenant, so it takes the
/// tenant-wide export level as well as the edit level.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_section_sheet_takes_the_export_level(pool: PgPool) {
    let mut w = world(pool).await;
    let editor = w.holder("TENANT", None).await;
    let uri = "/api/v1/employee-records/family?export_purpose=INTERNAL_REVIEW";
    let (status, body) = editor.call("GET", uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "edit alone: {body}");
    assert_eq!(support::count(&w.pool, "excel_export_logs", w.org).await, 0);

    let export = w
        .role(
            "Register download",
            json!([{ "domain": "hr_basic", "levels": ["export"] }]),
        )
        .await;
    w.grant(editor.user, &export, "TENANT", None).await;
    let (status, body) = editor.call("GET", uri, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "no passkey: {body}");
    assert_eq!(body["error"]["code"], "step_up_required", "{body}");
    assert_eq!(support::count(&w.pool, "excel_export_logs", w.org).await, 0);
    let refused = refusals(&w.pool, w.org, "employee.record.export_refused").await;
    assert_eq!(refused, ["step_up_required"]);
    let mut key = SoftKey::enroll(&w.pool, OrgId::from_uuid(w.org), editor.user).await;
    let file = file_binding(&["employee-records", "family", "INTERNAL_REVIEW"]);
    let passkey = key.step_up_for(&w.pool, editor.user, file).await;
    // The pages after the first go with the same passkey, but only once the first has used it up.
    let next = format!("{uri}&after={}", uuid::Uuid::nil());
    let (status, body) = csv_with(&editor, &next, Some(&passkey)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "not used yet: {body}");
    let (status, body) = csv_with(&editor, uri, Some(&passkey)).await;
    assert_eq!(status, StatusCode::OK, "edit and export: {body}");
    let (status, body) = csv_with(&editor, &next, Some(&passkey)).await;
    assert_eq!(status, StatusCode::OK, "the next page: {body}");
    assert_eq!(support::count(&w.pool, "excel_export_logs", w.org).await, 2);
    for other in [uri, &next.replace("INTERNAL_REVIEW", "OTHER")] {
        let (status, body) = csv_with(&editor, other, Some(&passkey)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{other}: {body}");
    }
}
