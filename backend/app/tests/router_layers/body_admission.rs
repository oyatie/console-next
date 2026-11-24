// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn sign_in_routes_have_a_separate_body_allowance(pool: PgPool) {
    use console_platform_auth_rest::{
        DEVICE_LOGIN_POLL_PATH, OTP_REDEEM_PATH, PASSKEY_LOGIN_FINISH_PATH,
        PASSKEY_LOGIN_START_PATH, PASSKEY_REGISTER_FINISH_PATH, TOKEN_REFRESH_PATH,
    };

    let (_, public) = keys();
    let app = build_router(app_state(pool, public));
    for path in [
        OTP_REDEEM_PATH,
        PASSKEY_LOGIN_START_PATH,
        TOKEN_REFRESH_PATH,
        DEVICE_LOGIN_POLL_PATH,
        PASSKEY_LOGIN_FINISH_PATH,
        PASSKEY_REGISTER_FINISH_PATH,
    ] {
        let mut json = "{".to_owned();
        json.extend(std::iter::repeat_n(' ', 16 * 1024 - json.len()));
        for (extra, expected) in [
            ("", StatusCode::BAD_REQUEST),
            (" ", StatusCode::PAYLOAD_TOO_LARGE),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::post(path)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(format!("{json}{extra}")))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected, "{path}");
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_fragmented_sign_in_leaves_a_tenant_command_admitted(pool: PgPool) {
    use futures::{StreamExt, stream};
    use std::convert::Infallible;
    let (private, public) = keys();
    let token = issue_token(&pool, private.as_bytes(), public.as_bytes(), "ADMIN").await;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    let app = build_router(app_state(runtime, public));
    let (waiting, read) = tokio::sync::oneshot::channel();
    let (finish, tail) = tokio::sync::oneshot::channel();
    let first = format!("{{{}", " ".repeat(16 * 1024 - 2));
    let frames = stream::iter([Ok::<_, Infallible>(first)]).chain(stream::once(async move {
        waiting.send(()).unwrap();
        tail.await.unwrap();
        Ok("}".to_owned())
    }));
    let sign_in = tokio::spawn(
        app.clone().oneshot(
            Request::post(console_platform_auth_rest::OTP_REDEEM_PATH)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from_stream(frames))
                .unwrap(),
        ),
    );
    read.await.unwrap();
    let command = Request::post("/api/v1/org-changes")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(
        app.oneshot(command).await.unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    finish.send(()).unwrap();
    assert_eq!(
        sign_in.await.unwrap().unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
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
    let token = issue_token(&pool, private.as_bytes(), public.as_bytes(), "ADMIN").await;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    let metrics = console_app::install_metrics_recorder().unwrap();
    let refusals = || {
        metrics
            .render()
            .lines()
            .find_map(|line| line.strip_prefix("request_body_budget_refusals_total "))
            .map(|count| count.parse::<u64>().unwrap())
            .unwrap_or(0)
    };

    for (path, limit) in [
        (
            "/api/v1/org-changes",
            console_platform_request_context::DEFAULT_REQUEST_BODY_BYTES,
        ),
        #[cfg(feature = "mail")]
        (console_comms_rest::MAIL_MOX_WEBHOOK_PATH, 512 * 1024),
        ("/api/v1/client-errors", 2048),
    ] {
        let charge = limit * 128;
        for (budget, admitted) in [(charge - 1, false), (charge, true)] {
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
                let before = refusals();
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
                    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{path}");
                    assert!(response.headers().contains_key(header::RETRY_AFTER));
                    assert_eq!(json_body(response).await["error"]["code"], "unavailable");
                }
                assert_eq!(refusals() - before, u64::from(!admitted), "{path}");
            }
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn json_readers_refuse_binary_media(pool: PgPool) {
    let (private, public) = keys();
    let token = issue_token(&pool, private.as_bytes(), public.as_bytes(), "ADMIN").await;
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
    let token = issue_token(&pool, private.as_bytes(), public.as_bytes(), "ADMIN").await;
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
