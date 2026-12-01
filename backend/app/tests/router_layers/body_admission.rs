// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

async fn admin_token(pool: &PgPool, private: &str, public: &str) -> String {
    let branch =
        console_platform_test_support::seed_branch(pool, "Body region", "Body branch").await;
    let admin = console_platform_test_support::seed_user(pool, "Body actor", "ADMIN", branch).await;
    issue_token(
        pool,
        private.as_bytes(),
        public.as_bytes(),
        admin,
        "ADMIN",
        vec![branch],
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn auth_json_readers_enforce_the_wire_limit(pool: PgPool) {
    use console_platform_auth_rest as auth;
    use http::Method;

    let (_, public) = keys();
    let app = build_router(app_state(pool, public));
    let credential =
        auth::AUTH_PASSKEY_PATH_TEMPLATE.replace("{id}", &uuid::Uuid::nil().to_string());
    let readers = auth::AUTH_ROUTE_PATHS
        .iter()
        .copied()
        .filter(|path| {
            !matches!(
                *path,
                auth::AUTH_PASSKEYS_PATH
                    | auth::AUTH_PASSKEY_LABEL_POLICY_PATH
                    | auth::AUTH_PASSKEY_PATH_TEMPLATE
                    | auth::GROUP_ADMIN_GROUPS_PATH
                    | auth::DEVICE_LOGIN_START_PATH
                    | auth::PRIVACY_CONSENT_STATUS_PATH
            )
        })
        .map(|path| (Method::POST, path))
        .chain([
            (Method::PATCH, credential.as_str()),
            (Method::DELETE, credential.as_str()),
        ]);
    #[cfg(feature = "dev-auth")]
    let readers = readers.chain([(Method::POST, auth::DEV_AUTH_SESSION_PATH)]);
    let limit = 16 * 1024;
    for (method, path) in readers {
        for (len, expected) in [
            (limit, StatusCode::BAD_REQUEST),
            (limit + 1, StatusCode::PAYLOAD_TOO_LARGE),
        ] {
            let request = Request::builder()
                .method(method.clone())
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(" ".repeat(len)))
                .unwrap();
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                expected,
                "{method} {path} ({len} bytes)"
            );
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ordinary_json_refuses_excess_bytes_before_reading_the_next_frame(pool: PgPool) {
    use axum::body::Bytes;
    use std::convert::Infallible;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (private, public) = keys();
    let token = admin_token(&pool, &private, &public).await;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    let app = build_router(app_state(runtime, public));
    let limit = 512 * 1024;
    for (len, expected) in [
        (limit, StatusCode::UNPROCESSABLE_ENTITY),
        (limit + 1, StatusCode::PAYLOAD_TOO_LARGE),
        (
            console_platform_request_context::DEFAULT_REQUEST_BODY_BYTES - 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (2, StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let first = Bytes::from(format!("{{}}{}", " ".repeat(len - 2)));
        let read_tail = Arc::new(AtomicBool::new(false));
        let tail = read_tail.clone();
        let frames = futures::StreamExt::chain(
            futures::stream::iter([Ok::<_, Infallible>(first)]),
            futures::stream::once(async move {
                tail.store(true, Ordering::Relaxed);
                Ok(Bytes::new())
            }),
        );
        let request = Request::post("/api/v1/org-changes")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from_stream(frames))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            expected,
            "{len} bytes"
        );
        assert_eq!(
            read_tail.load(Ordering::Relaxed),
            len <= limit,
            "{len} bytes"
        );
    }
}

#[cfg(feature = "mail")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn webhook_checks_credentials_before_reading_the_delivery(pool: PgPool) {
    let (_, public) = keys();
    let mut config = app_config(public);
    config.mail_mox_webhook_secret = Some("test-delivery-key".to_owned());
    let app = build_router(AppState::new(config, DatabaseDependency::Postgres(pool)).unwrap());
    let body = Body::from_stream(futures::stream::poll_fn(
        |_| -> std::task::Poll<Option<Result<axum::body::Bytes, std::io::Error>>> {
            panic!("the webhook polled a delivery before checking its credential")
        },
    ));
    let request = Request::post(console_comms_rest::MAIL_MOX_WEBHOOK_PATH)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap();
    assert_eq!(
        app.oneshot(request).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[cfg(feature = "mail")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_delivery_has_room_for_text_and_html_with_a_bounded_wire_size(pool: PgPool) {
    let (_, public) = keys();
    let mut config = app_config(public);
    config.mail_mox_webhook_secret = Some("test-delivery-key".to_owned());
    let app = build_router(AppState::new(config, DatabaseDependency::Postgres(pool)).unwrap());
    let mut delivery = serde_json::json!({
        "Meta": {"MsgID":1, "RcptTo":"unknown@example.invalid", "MailboxName":"Inbox"},
        "Text":"x".repeat(200_000), "HTML":"y".repeat(200_000),
    })
    .to_string();
    for (len, status) in [
        (512 * 1024, StatusCode::OK),
        (512 * 1024 + 1, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        delivery.extend(std::iter::repeat_n(' ', len - delivery.len()));
        let request = Request::post(console_comms_rest::MAIL_MOX_WEBHOOK_PATH)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, "Bearer test-delivery-key")
            .body(Body::from(delivery.clone()))
            .unwrap();
        assert_eq!(app.clone().oneshot(request).await.unwrap().status(), status);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn route_readers_share_the_json_admission_boundary(pool: PgPool) {
    let (private, public) = keys();
    let token = admin_token(&pool, &private, &public).await;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    for (path, limit) in [
        ("/api/v1/org-changes", 512 * 1024),
        #[cfg(feature = "mail")]
        (console_comms_rest::MAIL_MOX_WEBHOOK_PATH, 512 * 1024),
        ("/api/v1/client-errors", 2048),
    ] {
        let budget_for_four = limit * 128 * 4;
        for (budget, admitted) in [(budget_for_four - 1, false), (budget_for_four, true)] {
            let mut config = app_config(public.clone());
            config.request_body_memory_bytes = budget;
            #[cfg(feature = "mail")]
            {
                config.mail_mox_webhook_secret = Some(token.clone());
            }
            let app = build_router(
                AppState::new(config, DatabaseDependency::Postgres(runtime.clone())).unwrap(),
            );
            for element in ["0", "{}"] {
                let body = json_fixture::array_at_limit(element, limit);
                let response = app
                    .clone()
                    .oneshot(
                        Request::post(path)
                            .header(header::AUTHORIZATION, format!("Bearer {token}"))
                            .header(header::CONTENT_TYPE, "application/json")
                            .body(Body::from(body))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                if admitted {
                    assert!(
                        response.status().is_client_error(),
                        "{path}: {}",
                        response.status()
                    );
                    assert_ne!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
                } else {
                    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE, "{path}");
                    assert_eq!(
                        json_body(response).await["error"]["code"],
                        "payload_too_large"
                    );
                }
            }
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn json_readers_refuse_binary_media(pool: PgPool) {
    let (private, public) = keys();
    let token = admin_token(&pool, &private, &public).await;
    let config = app_config(public);
    #[cfg(feature = "mail")]
    let config = AppConfig {
        mail_mox_webhook_secret: Some(token.clone()),
        ..config
    };
    let app = build_router(AppState::new(config, DatabaseDependency::Postgres(pool)).unwrap());
    for path in [
        "/api/v1/client-errors",
        #[cfg(feature = "mail")]
        console_comms_rest::MAIL_MOX_WEBHOOK_PATH,
        #[cfg(feature = "financial")]
        "/api/v1/financial/purchase-requests/00000000-0000-0000-0000-000000000001/approve-admin",
        #[cfg(feature = "production")]
        console_production_rest::PRODUCTION_SOURCE_INGRESS_PATH,
    ] {
        let request = Request::post(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from("{}"))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "{path}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn command_ledger_binds_the_query_and_the_declared_representation(pool: PgPool) {
    let (private, public) = keys();
    let token = admin_token(&pool, &private, &public).await;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    let app = build_router(app_state(runtime, public));
    let query = "dry_run=false";
    let wire = r#"{ "step_up":{}, "value":1 }"#;
    for (media, expected, status) in [
        (
            "application/json-patch+json; charset=utf-8",
            r#"{"value":1}"#,
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "application/octet-stream",
            wire,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ),
    ] {
        let key = uuid::Uuid::new_v4().to_string();
        let response = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/org-changes?{query}"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, media)
                    .header("idempotency-key", &key)
                    .body(Body::from(wire))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{media}");
        let old_format = [
            query.len().to_be_bytes().as_slice(),
            query.as_bytes(),
            expected.as_bytes(),
        ]
        .concat();
        let matches: bool = sqlx::query_scalar("SELECT request_fingerprint = encode(sha256($2::bytea), 'hex') FROM command_outcomes WHERE idempotency_key = $1")
            .bind(key).bind(old_format).fetch_one(&pool).await.unwrap();
        assert!(matches, "{media} fingerprint must match its stored format");
    }
}
