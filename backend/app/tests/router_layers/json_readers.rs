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
    // Each route, and the request body that places a value where that route reads nested JSON.
    type Wrap = fn(&str) -> String;
    let readers: Vec<(String, Wrap)> = vec![
        (
            format!("/api/v1/employees/{nil}/lifecycle-events/{nil}/correct"),
            |value| format!(r#"{{"replacement":{value},"reason_code":"INPUT_ERROR"}}"#),
        ),
        #[cfg(feature = "workorder")]
        ("/api/v1/sync".to_owned(), |value| {
            format!(
                r#"{{"sync_id":"s","operations":[{{"request_id":"r","operation":"WORK_ORDER_START","created_at":"2026-06-12T09:00:00Z","payload":{value}}}]}}"#
            )
        }),
        #[cfg(feature = "registry")]
        ("/api/v1/object-actions/execute".to_owned(), |value| {
            format!(
                r#"{{"action_id":"equipment.update_profile","object_type":"equipment","object_id":"00000000-0000-0000-0000-000000000001","input":{value}}}"#
            )
        }),
    ];
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let large = format!(
        r#""{}""#,
        "x".repeat(console_platform_request_context::DEFAULT_REQUEST_BODY_BYTES)
    );
    for (path, body) in readers {
        for (value, refused) in [(&deep, None), (&large, Some(StatusCode::PAYLOAD_TOO_LARGE))] {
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
            assert!(status.is_client_error(), "{path}: {status}");
            if let Some(refused) = refused {
                assert_eq!(status, refused, "{path}");
            }
            let error = json_body(response).await;
            assert!(error["error"]["code"].is_string(), "{path}: {error}");
        }
    }
}
