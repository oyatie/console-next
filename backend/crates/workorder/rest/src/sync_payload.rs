// SPDX-License-Identifier: LicenseRef-Proprietary
//! The hash that binds an offline sync idempotency record to its operation.

use console_kernel_core::UserId;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use time::format_description::well_known::Rfc3339;

use super::{RestError, SyncOperationRequest};

/// The hash that binds an idempotency record to its operation, and the envelope it covers.
pub(super) struct SyncPayloadDigest {
    pub(super) hash: String,
    pub(super) envelope: Box<RawValue>,
}

/// The sha256 hash that binds an idempotency record to its operation content,
/// taken over the envelope re-serialized from parsed values. Stored hashes
/// depend on these exact bytes, including the key order the parser keeps.
pub(super) fn sync_payload_hash(
    user_id: UserId,
    sync_id: &str,
    operation: &SyncOperationRequest,
) -> Result<SyncPayloadDigest, RestError> {
    let created_at = operation
        .created_at
        .format(&Rfc3339)
        .map_err(|err| RestError::internal(format!("invalid client_created_at: {err}")))?;
    // The payload text was only checked for syntax; parsing it applies the depth limit.
    let payload: serde_json::Value =
        serde_json::from_str(operation.payload.get()).map_err(|err| RestError {
            code_override: Some("bad_request"),
            ..RestError::bad_request(format!("invalid sync payload: {err}"))
        })?;
    let mut envelope = serde_json::json!({
        "user_id": user_id.to_string(),
        "sync_id": sync_id,
        "operation_type": operation.operation.as_db_str(),
        "client_created_at": created_at,
    });
    // Moved in last, where `json!` would place it, without the deep copy `json!` makes.
    envelope["payload"] = payload;
    let envelope = serde_json::to_string(&envelope)?;
    Ok(SyncPayloadDigest {
        hash: hex::encode(Sha256::digest(&envelope)),
        envelope: RawValue::from_string(envelope)?,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{StatusCode, SyncBatchRequest};
    use super::sync_payload_hash;
    use console_kernel_core::UserId;
    use sha2::{Digest, Sha256};
    use time::format_description::well_known::Rfc3339;

    fn batch(payload: &str) -> SyncBatchRequest {
        serde_json::from_str(&format!(
            r#"{{"sync_id":"sync-1","operations":[{{"request_id":"op-1",
                "operation":"WORK_ORDER_REPORT","created_at":"2026-06-12T09:00:00.5+09:00",
                "payload":{payload}}}]}}"#
        ))
        .expect("the batch decodes")
    }

    #[test]
    fn a_decoded_operation_keeps_its_payload_as_sent() {
        let payload =
            r#"{ "work_order_id" : "00000000-0000-0000-0000-000000000001", "diagnosis": "A" }"#;
        assert_eq!(batch(payload).operations[0].payload.get(), payload);
    }

    /// Stored hashes were taken over the envelope of the payload parsed into a value.
    #[test]
    fn the_payload_hash_covers_the_stored_envelope_format() {
        let user = UserId::new();
        for payload in [
            r#"{"z": 1, "a": {"y": [1.50, -0.0, 1e2], "b": "é😀"}}"#,
            r#"  [ 1 , "two" , null , true , { } ]  "#,
            r#""quoted \"text\" with \/ a slash""#,
            "123456789012345678901234",
            r#"{"twice": 1, "twice": 2}"#,
        ] {
            let operation = &batch(payload).operations[0];
            let stored = serde_json::to_vec(&serde_json::json!({
                "user_id": user.to_string(),
                "sync_id": "sync-1",
                "operation_type": "WORK_ORDER_REPORT",
                "client_created_at": operation.created_at.format(&Rfc3339).expect("formats"),
                "payload": serde_json::from_str::<serde_json::Value>(payload).expect("parses"),
            }))
            .expect("serializes");
            let digest = sync_payload_hash(user, "sync-1", operation).expect("hashes");
            assert_eq!(digest.envelope.get().as_bytes(), stored, "{payload}");
            assert_eq!(
                digest.hash,
                hex::encode(Sha256::digest(&stored)),
                "{payload}"
            );
        }
    }

    #[test]
    fn a_payload_past_the_depth_limit_is_a_bad_request() {
        let nested = format!("{}{}", "[".repeat(200), "]".repeat(200));
        let operation = &batch(&nested).operations[0];
        let refused = sync_payload_hash(UserId::new(), "sync-1", operation)
            .err()
            .expect("the parser refuses the depth");
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        assert_eq!(refused.code(), "bad_request");
    }
}
