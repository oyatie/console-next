// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The requests that carry a nested JSON value refuse one too deep for the parser or too large
/// for the body limit with a typed error, before any of it is held as a parsed tree.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nested_json_readers_refuse_excess_depth_and_size_with_a_typed_error(pool: PgPool) {
    let (private_pem, public_pem) = keys();
    let branch =
        console_platform_test_support::seed_branch(&pool, "Reader region", "Reader branch").await;
    let admin =
        console_platform_test_support::seed_user(&pool, "Reader actor", "ADMIN", branch).await;
    // The module gates refuse an unenrolled tenant before the body is read.
    for module in ["work_orders", "equipment"] {
        sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,$2,true,'json-readers-test')")
            .bind(OrgId::one().as_uuid())
            .bind(module)
            .execute(&pool)
            .await
            .unwrap();
    }
    let token = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_pem.as_bytes(),
        admin,
        "ADMIN",
        vec![branch],
    )
    .await;
    let service = build_router(app_state(
        console_platform_test_support::runtime_role_pool(&pool).await,
        public_pem,
    ));
    let nil = "00000000-0000-0000-0000-000000000001";
    // Each route, the request body that places a value where that route reads nested JSON, and
    // the refusal of a value too deep to parse.
    type Wrap = fn(&str) -> String;
    let bad_request = (StatusCode::BAD_REQUEST, "bad_request");
    let readers: Vec<(String, Wrap, (StatusCode, &str))> = vec![
        (
            format!("/api/v1/employees/{nil}/lifecycle-events/{nil}/correct"),
            |value| format!(r#"{{"replacement":{value},"reason_code":"INPUT_ERROR"}}"#),
            bad_request,
        ),
        #[cfg(feature = "workorder")]
        (
            "/api/v1/sync".to_owned(),
            |value| {
                format!(
                    r#"{{"sync_id":"s","operations":[{{"request_id":"r","operation":"WORK_ORDER_START","created_at":"2026-06-12T09:00:00Z","payload":{value}}}]}}"#
                )
            },
            bad_request,
        ),
        // The input is read only after the step-up, which this request lacks.
        #[cfg(feature = "registry")]
        (
            "/api/v1/object-actions/execute".to_owned(),
            |value| {
                format!(
                    r#"{{"action_id":"equipment.update_profile","object_type":"equipment","object_id":"00000000-0000-0000-0000-000000000001","input":{value}}}"#
                )
            },
            (
                StatusCode::PRECONDITION_REQUIRED,
                "passkey_step_up_required",
            ),
        ),
    ];
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let large = format!(
        r#""{}""#,
        "x".repeat(console_platform_request_context::DEFAULT_REQUEST_BODY_BYTES)
    );
    let too_large = (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large");
    for (path, body, too_deep) in readers {
        for (value, (refused, code)) in [(&deep, too_deep), (&large, too_large)] {
            let response = service
                .clone()
                .oneshot(
                    Request::post(&path)
                        .header(header::AUTHORIZATION, format!("Bearer {token}"))
                        .header(header::CONTENT_TYPE, "application/json")
                        .header("x-device-id", "json-readers-device")
                        .body(Body::from(body(value)))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let error = json_body(response).await;
            assert_eq!(status, refused, "{path}: {error}");
            assert_eq!(error["error"]["code"], code, "{path}: {error}");
        }
    }
}
