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
    let config = crate::AppConfig::from_pairs(std::iter::empty::<(&str, &str)>()).unwrap();
    let app = with_body_budget(app, config.request_body_memory_bytes);
    for element in ["0", "{}", r#"{"x":0}"#] {
        let json = fixture::array_at_limit(element, MAX_REQUEST_BODY_BYTES);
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
    let app = with_body_budget(
        Router::new().route("/read", post(|_: Bytes| async {})),
        2 * JSON_MEMORY_PER_BYTE,
    );
    let body = stream::iter([Ok::<_, Infallible>(Bytes::from_static(b"0"))]);
    let body = futures::StreamExt::chain(body, stream::pending());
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
