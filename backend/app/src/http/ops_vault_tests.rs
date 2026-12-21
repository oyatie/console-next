// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use axum::extract::State;
use axum::response::IntoResponse;
use http::StatusCode;

use super::readyz;
use crate::config::AppConfig;
use crate::state::{AppState, DatabaseDependency};

/// `vault_ready`: the startup check's answer, or `None` to keep what `AppState::new` decided.
async fn answer(require: bool, vault_ready: Option<bool>) -> (StatusCode, String) {
    let mut pairs = vec![("CONSOLE_HTTP_ADDR", "127.0.0.1:0")];
    pairs.extend(require.then_some(("CONSOLE_REQUIRE_RRN_VAULT", "1")));
    let mut state = AppState::new(
        AppConfig::from_pairs(pairs).unwrap(),
        DatabaseDependency::NotConfigured,
    )
    .unwrap();
    if let Some(ready) = vault_ready {
        state.rrn_vault_ready = ready;
    }
    let response = readyz(State(state)).await.into_response();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn a_required_vault_without_keys_answers_not_ready_and_names_no_key() {
    let (status, body) = answer(true, Some(false)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("\"status\":\"not_ready\""));
    for secret_hint in ["RRN", "KEY", "HMAC", "MASTER", "vault"] {
        assert!(
            !body.contains(secret_hint),
            "the public readiness response exposed vault configuration"
        );
    }
}

#[tokio::test]
async fn a_required_vault_with_keys_answers_ready() {
    assert_eq!(answer(true, Some(true)).await.0, StatusCode::OK);
}

#[tokio::test]
async fn without_the_flag_readiness_ignores_the_vault() {
    assert_eq!(answer(false, None).await.0, StatusCode::OK);
}
