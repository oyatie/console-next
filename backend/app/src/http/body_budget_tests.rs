// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use axum::{Json, Router};
use futures::{FutureExt, stream};
use std::convert::Infallible;
use std::sync::Arc;
use tokio::sync::Notify;
use tower::ServiceExt;

#[path = "../../tests/support/json_body.rs"]
mod fixture;

use super::*;

fn request(path: &str, body: Body) -> Request<Body> {
    Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap()
}

#[cfg(target_pointer_width = "64")]
#[test]
fn a_chunk_charge_must_fit_the_semaphore_permit_count() {
    let largest = usize::try_from(u32::MAX).unwrap();
    let budget = BodyBudget::new(largest + 1);
    assert!(budget.reserve(largest).is_ok());
    assert_eq!(
        budget.reserve(largest + 1).unwrap_err(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[tokio::test]
async fn body_memory_is_shared_across_routes_until_the_handler_returns() {
    let release = Arc::new(Notify::new());
    let admitted = Arc::new(Notify::new());
    let app = Router::new()
        .route(
            "/hold",
            post({
                let release = release.clone();
                let admitted = admitted.clone();
                move |Json(value): Json<serde_json::Value>| async move {
                    admitted.notify_one();
                    release.notified().await;
                    drop(value);
                }
            }),
        )
        .route("/read", post(|_: Bytes| async {}));
    let wire_bytes = 1024;
    let charge = wire_bytes * JSON_MEMORY_PER_BYTE;
    let budget = BodyBudget::new(4 * charge);
    let pool = budget.pool.clone();
    let _other_handlers = pool
        .try_acquire_many(u32::try_from(3 * charge).unwrap())
        .unwrap();
    let app = app.layer(from_fn_with_state(budget, charge_body_memory));
    for element in ["0", "{}", r#"{"x":0}"#] {
        let json = fixture::array_at_limit(element, wire_bytes);
        let reading = app.clone().oneshot(request("/hold", Body::from(json)));
        tokio::pin!(reading);
        assert!(
            tokio::select! {
                () = admitted.notified() => true,
                _ = &mut reading => false,
            },
            "the handler must hold the value until released"
        );
        let refused = app
            .clone()
            .oneshot(request("/read", Body::from("0")))
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            refused.headers()[header::RETRY_AFTER],
            crate::http::overload::RETRY_AFTER_SECS
        );
        assert_eq!(
            app.clone()
                .oneshot(request("/read", Body::empty()))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        release.notify_one();
        assert_eq!(reading.await.unwrap().status(), StatusCode::OK);
        assert_eq!(
            app.clone()
                .oneshot(request("/read", Body::from("0")))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
    }
}

#[tokio::test]
async fn streamed_bytes_are_charged_as_read_and_cancellation_returns_them() {
    let budget = BodyBudget::new(8 * JSON_MEMORY_PER_BYTE);
    let pool = budget.pool.clone();
    let _other_handlers = pool
        .try_acquire_many(u32::try_from(6 * JSON_MEMORY_PER_BYTE).unwrap())
        .unwrap();
    let app = Router::new()
        .route("/read", post(|_: Bytes| async {}))
        .layer(from_fn_with_state(budget, charge_body_memory));
    let body = stream::iter([Ok::<_, Infallible>(Bytes::from_static(b"0"))]);
    let body = body.chain(stream::pending());
    let mut reading = Box::pin(
        app.clone()
            .oneshot(request("/read", Body::from_stream(body))),
    );
    assert!(reading.as_mut().now_or_never().is_none());
    let send = |bytes| app.clone().oneshot(request("/read", Body::from(bytes)));
    assert_eq!(send("1").await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        send("12").await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    drop(reading);
    assert_eq!(send("12").await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn upload_rate_applies_to_each_chunk() {
    let app = with_body_budget(Router::new().route("/read", post(|_: Bytes| async {})), 36);
    for media_type in [
        "application/octet-stream",
        "multipart/form-data; boundary=example",
    ] {
        for (len, expected) in [(3, StatusCode::OK), (4, StatusCode::PAYLOAD_TOO_LARGE)] {
            let chunks =
                stream::iter((0..len).map(|_| Ok::<_, Infallible>(Bytes::from_static(b"x"))));
            let request = Request::post("/read")
                .header(header::CONTENT_TYPE, media_type)
                .body(Body::from_stream(chunks))
                .unwrap();
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                expected,
                "{media_type}"
            );
        }
    }
}

#[tokio::test]
async fn a_document_upload_and_an_ordinary_command_fit_in_either_order() {
    let app = with_body_budget(
        Router::new()
            .route("/read", post(|_: Bytes| async {}))
            .layer(axum::extract::DefaultBodyLimit::max(
                console_entity_domain::document::MAX_BYTES,
            )),
        crate::AppConfig::from_pairs(std::iter::empty::<(&str, &str)>())
            .unwrap()
            .request_body_memory_bytes,
    );
    let upload = Bytes::from(vec![0; console_entity_domain::document::MAX_BYTES]);
    let command = Bytes::from_static(br#"{"name":"company"}"#);
    for ((first_kind, first), (second_kind, second)) in [
        (
            ("application/octet-stream", &upload),
            ("application/json", &command),
        ),
        (
            ("application/json", &command),
            ("application/octet-stream", &upload),
        ),
    ] {
        let (finish, tail) = tokio::sync::oneshot::channel::<()>();
        let chunks = stream::once(std::future::ready(Ok::<_, Infallible>(first.clone()))).chain(
            stream::once(async move {
                tail.await.unwrap();
                Ok(Bytes::new())
            }),
        );
        let held = app.clone().oneshot(
            Request::post("/read")
                .header(header::CONTENT_TYPE, first_kind)
                .body(Body::from_stream(chunks))
                .unwrap(),
        );
        tokio::pin!(held);
        assert!(held.as_mut().now_or_never().is_none());
        let other = app
            .clone()
            .oneshot(
                Request::post("/read")
                    .header(header::CONTENT_TYPE, second_kind)
                    .body(Body::from(second.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(other.status(), StatusCode::OK);
        finish.send(()).unwrap();
        assert_eq!(held.await.unwrap().status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn the_budget_covers_every_media_type_axum_will_decode_as_json() {
    let app = with_body_budget(
        Router::new().route("/json", post(|_: Json<serde_json::Value>| async {})),
        4 * JSON_MEMORY_PER_BYTE - 1,
    );
    for media in [
        "application/json",
        "application/example+json",
        "application/json+xml",
    ] {
        let request = Request::post("/json")
            .header(header::CONTENT_TYPE, media)
            .body(Body::from("0"))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            StatusCode::PAYLOAD_TOO_LARGE,
            "{media}"
        );
    }
}

#[tokio::test]
async fn the_upload_ceiling_applies_to_the_sum_of_its_frames() {
    let max_wire_bytes = 11;
    let app = with_body_budget(
        Router::new()
            .route("/upload", post(|_: Bytes| async {}))
            .layer(axum::extract::DefaultBodyLimit::max(max_wire_bytes + 1)),
        max_wire_bytes * UPLOAD_MEMORY_PER_BYTE * 4,
    );
    let chunk = Bytes::from_static(b"abcd");
    for (len, status) in [
        (max_wire_bytes, StatusCode::OK),
        (max_wire_bytes + 1, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let frames = (0..len).step_by(chunk.len()).map({
            let chunk = chunk.clone();
            move |start| Ok::<_, Infallible>(chunk.slice(..(len - start).min(chunk.len())))
        });
        let response = app
            .clone()
            .oneshot(
                Request::post("/upload")
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .body(Body::from_stream(stream::iter(frames)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
}
