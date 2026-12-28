// SPDX-License-Identifier: LicenseRef-Proprietary
use super::test_support::{Fixture, body};
use console_platform_test_support::MIGRATOR;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

/// Handlers parse the key as a UUID, so another spelling of it is the same command: it neither runs
/// again nor compares other inputs.
#[sqlx::test(migrator = "MIGRATOR")]
async fn every_spelling_of_a_key_is_one_command(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let key = uuid::Uuid::new_v4();
    let sent = json!({"value":"original"});
    let first = f.send(&key.to_string(), sent.clone()).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let id = f.outcome(&key.to_string()).await.id;
    for spelling in [
        key.to_string().to_uppercase(),
        key.simple().to_string(),
        key.braced().to_string(),
        key.urn().to_string(),
        format!(" {key} "),
    ] {
        let again = f.send(&spelling, sent.clone()).await;
        assert!(again.status().is_success(), "{spelling}");
        let other = f.send(&spelling, json!({"value":"changed"})).await;
        assert_eq!(other.status(), StatusCode::CONFLICT, "{spelling}");
        // Blanks around a header are no part of its value.
        assert_eq!(f.outcome(spelling.trim()).await.id, id, "{spelling}");
    }
    assert_eq!(f.writes().await, 1);
    // The handler behind the layer reads the same spelling.
    let key = uuid::Uuid::new_v4();
    let read = f
        .send(&key.simple().to_string(), json!({"mode":"key"}))
        .await;
    assert_eq!(body(read).await["value"], key.to_string());
}
