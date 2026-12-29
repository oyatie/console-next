//! `Idempotency-Key` reservations for create endpoints (`api_idempotency_keys`,
//! migration 0243).
//!
//! Same shape as the employee-create reservation: `INSERT .. ON CONFLICT DO
//! NOTHING` then `SELECT .. FOR UPDATE` in the caller's transaction, so a
//! concurrent same-key request waits on the row and then replays the committed
//! response. A failed create rolls the reservation back with it.

mod replay;
pub use replay::record as record_legacy_replay;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

const TABLE: &str = "api_idempotency_keys";

pub const IDEMPOTENCY_KEY_HEADER: &str = "Idempotency-Key";
pub const IDEMPOTENCY_KEY_REQUIRED: &str = "Idempotency-Key header is required";
pub const IDEMPOTENCY_KEY_LENGTH: &str = "Idempotency-Key must be 16..200 characters";
pub const IDEMPOTENCY_KEY_REUSED: &str = "idempotency key was reused with a different request";

/// The trimmed key, or the message of the 422 to return. Characters, not bytes:
/// the DB CHECK is `char_length`. A UUID is one key however it is spelled (capitals, braces, no
/// hyphens, `urn:uuid:`), as for every reader that parses it.
pub fn validate_idempotency_key(raw: Option<&str>) -> Result<String, &'static str> {
    let key = raw.map(str::trim).ok_or(IDEMPOTENCY_KEY_REQUIRED)?;
    if (16..=200).contains(&key.chars().count()) {
        Ok(Uuid::parse_str(key).map_or_else(|_| key.to_owned(), |id| id.to_string()))
    } else {
        Err(IDEMPOTENCY_KEY_LENGTH)
    }
}

#[derive(Debug)]
pub enum IdempotencyClaim {
    /// First use: run the create, then [`complete_idempotency_key`].
    Fresh,
    /// Exact replay: return this stored response (HTTP 200).
    Replay(Value),
    /// Same key, different request: 409 [`IDEMPOTENCY_KEY_REUSED`].
    Mismatch,
}

/// Reserve `key` for `operation` in the transaction's tenant (`app.current_org`
/// must already be armed). `request` is the canonical request; its keyed digest,
/// without any passkey envelope, is the fingerprint.
pub async fn claim_idempotency_key(
    tx: &mut Transaction<'_, Postgres>,
    operation: &str,
    key: &str,
    request: &Value,
) -> Result<IdempotencyClaim, sqlx::Error> {
    let mut canonical = request.clone();
    crate::request_fingerprint::without_proofs(&mut canonical);
    let input = canonical.to_string();
    let org: Uuid =
        sqlx::query_scalar("SELECT NULLIF(current_setting('app.current_org', true), '')::UUID")
            .fetch_one(tx.as_mut())
            .await?;
    let (digest, version) = crate::request_fingerprint::keyed(org, TABLE, input.as_bytes())
        .map_err(|_| sqlx::Error::Protocol("request fingerprint key unavailable".into()))?;
    sqlx::query(
        "INSERT INTO api_idempotency_keys (org_id, operation, idempotency_key, request_fingerprint, request_fingerprint_key) \
         VALUES ($4, $1, $2, $3, $5) \
         ON CONFLICT (org_id, operation, idempotency_key) DO NOTHING",
    )
    .bind(operation)
    .bind(key)
    .bind(digest)
    .bind(org)
    .bind(version)
    .execute(tx.as_mut())
    .await?;
    let (stored, version, created_at, response): (
        String,
        Option<i16>,
        OffsetDateTime,
        Option<Value>,
    ) = sqlx::query_as(
        "SELECT request_fingerprint, request_fingerprint_key, created_at, response \
             FROM api_idempotency_keys \
             WHERE org_id = $3 AND operation = $1 AND idempotency_key = $2 \
             FOR UPDATE",
    )
    .bind(operation)
    .bind(key)
    .bind(org)
    .fetch_one(tx.as_mut())
    .await?;
    let same = crate::request_fingerprint::matches(
        org,
        TABLE,
        input.as_bytes(),
        &stored,
        version,
        created_at,
    )
    .map_err(|_| sqlx::Error::Protocol("request fingerprint key unavailable".into()))?
        == Some(true);
    if let (true, Some(response)) = (same, &response) {
        replay::settle(tx, operation, request, response).await?;
    }
    Ok(match (same, response) {
        (false, _) => IdempotencyClaim::Mismatch,
        (true, Some(response)) => IdempotencyClaim::Replay(response),
        (true, None) => IdempotencyClaim::Fresh,
    })
}

/// Store the response an exact replay of `key` returns.
pub async fn complete_idempotency_key(
    tx: &mut Transaction<'_, Postgres>,
    operation: &str,
    key: &str,
    response: &Value,
) -> Result<(), sqlx::Error> {
    let mut response = response.clone();
    crate::request_fingerprint::for_storage(&mut response);
    let response = &response;
    crate::command_outcomes::set_result(tx, response)
        .await
        .map_err(|error| match error {
            crate::DbError::Sqlx(error) => error,
            _ => sqlx::Error::Protocol("command result serialization failed".into()),
        })?;
    sqlx::query(
        "UPDATE api_idempotency_keys SET response = $3, completed_at = now() \
         WHERE org_id = NULLIF(current_setting('app.current_org', true), '')::UUID \
           AND operation = $1 AND idempotency_key = $2",
    )
    .bind(operation)
    .bind(key)
    .bind(response)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
