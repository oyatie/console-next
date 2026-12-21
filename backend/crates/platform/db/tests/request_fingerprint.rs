// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! An idempotency reservation keeps a keyed fingerprint and a response without secrets; a retry
//! still matches by content, and a passkey ceremony is proof, not content.
#[allow(dead_code)]
#[path = "command_ledger_support/mod.rs"]
mod support;
use console_platform_db::{
    DbError,
    idempotency::{IdempotencyClaim, claim_idempotency_key, complete_idempotency_key},
    with_org_conn,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use support::Fixture;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
const RRN: &str = "9001011234567";
const KEY: &str = "keyed-reservation-0001";

fn request(rrn: &str, ceremony: &str) -> Value {
    json!({"name":"Kim","rrn":rrn,"step_up":{"binding":{"ceremony_id":ceremony},"assertion":{"signature":"planted"}}})
}

async fn claim(f: &Fixture, request: Value, response: Option<Value>) -> IdempotencyClaim {
    with_org_conn::<_, _, DbError>(&f.rt, f.org, move |tx| {
        Box::pin(async move {
            let claim = claim_idempotency_key(tx, "users.create", KEY, &request).await?;
            if let (IdempotencyClaim::Fresh, Some(response)) = (&claim, response) {
                complete_idempotency_key(tx, "users.create", KEY, &response).await?;
            }
            Ok(claim)
        })
    })
    .await
    .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_reservation_is_keyed_keeps_no_secret_and_still_matches_by_content(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let first = request(RRN, "first");
    let kept = json!({"id":"user-1","rrn":RRN,"step_up":{"assertion":{"signature":"planted"}}});
    assert!(matches!(
        claim(&f, first.clone(), Some(kept)).await,
        IdempotencyClaim::Fresh
    ));
    let (unkeyed, stored, key, response): (String, String, Option<i16>, Value) = sqlx::query_as(
        "SELECT encode(sha256(convert_to($2,'UTF8')),'hex'), request_fingerprint, request_fingerprint_key, response
         FROM api_idempotency_keys WHERE org_id=$1 AND idempotency_key=$3",
    )
    .bind(f.org.as_uuid())
    .bind(first.to_string())
    .bind(KEY)
    .fetch_one(&f.owner)
    .await
    .unwrap();
    assert_ne!(stored, unkeyed, "the fingerprint is not searchable offline");
    assert!(key.is_some_and(|version| version >= 2));
    assert_eq!(response, json!({"id":"user-1"}));
    match claim(&f, request(RRN, "second"), None).await {
        IdempotencyClaim::Replay(replayed) => assert_eq!(replayed, json!({"id":"user-1"})),
        other => panic!("a retry with a new ceremony must replay, got {other:?}"),
    }
    assert!(matches!(
        claim(&f, request("9001011234568", "third"), None).await,
        IdempotencyClaim::Mismatch
    ));
}
