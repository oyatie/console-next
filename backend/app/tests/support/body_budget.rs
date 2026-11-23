// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{StatusCode, header, request::Builder};
use serde_json::Value;
use tower::ServiceExt;

#[path = "json_body.rs"]
mod json_body;

pub async fn assert_refused(
    app: &Router,
    limit: usize,
    request_builder: impl Fn() -> Builder,
    code_pointer: &str,
) {
    for element in ["0", "{}"] {
        let body = json_body::array_at_limit(element, limit);
        let request = request_builder().body(Body::from(body)).unwrap();
        let path = request.uri().clone();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert!(
            response.headers().contains_key(header::RETRY_AFTER),
            "{path}"
        );
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            json.pointer(code_pointer).and_then(Value::as_str),
            Some("unavailable"),
            "{path}"
        );
    }
}
