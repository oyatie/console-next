// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use super::{LEGACY_WINDOW, for_storage, keyed, matches, without_proofs};
use serde_json::json;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const TABLE: &str = "command_outcomes";

#[test]
fn a_keyed_fingerprint_is_not_the_unkeyed_digest_and_is_bound_to_its_tenant() {
    let (org, other) = (Uuid::new_v4(), Uuid::new_v4());
    let input = br#"{"rrn":"9001011234567"}"#;
    let (digest, version) = keyed(org, TABLE, input).unwrap();
    assert!(version >= 2);
    assert_ne!(digest, hex::encode(Sha256::digest(input)));
    assert_ne!(digest, keyed(other, TABLE, input).unwrap().0);
    let now = OffsetDateTime::now_utc();
    assert!(matches(org, TABLE, input, &digest, Some(version), now).unwrap());
    assert!(
        !matches(
            org,
            TABLE,
            br#"{"rrn":"9001011234568"}"#,
            &digest,
            Some(version),
            now
        )
        .unwrap()
    );
    assert!(!matches(other, TABLE, input, &digest, Some(version), now).unwrap());
    assert!(
        !matches(org, TABLE, input, &digest, Some(99), now).unwrap(),
        "a key this server lacks"
    );
    assert!(
        !matches(org, TABLE, input, &digest, Some(1), now).unwrap(),
        "unkeyed versions are not keys"
    );
}

#[test]
fn an_unkeyed_digest_matches_only_inside_its_window() {
    let org = Uuid::new_v4();
    let input = br#"{"value":"legacy"}"#;
    let legacy = hex::encode(Sha256::digest(input));
    let now = OffsetDateTime::now_utc();
    assert!(matches(org, TABLE, input, &legacy, None, now - Duration::minutes(5)).unwrap());
    assert!(!matches(org, TABLE, b"{}", &legacy, None, now).unwrap());
    let expired = now - LEGACY_WINDOW - Duration::seconds(1);
    assert!(!matches(org, TABLE, input, &legacy, None, expired).unwrap());
}

#[test]
fn envelopes_leave_at_any_depth_and_secrets_leave_only_stored_copies() {
    let mut request = json!({
        "rrn": "9001011234567",
        "requires_step_up": true,
        "step_up": {"assertion": {"signature": "a"}},
        "items": [{"account_number": "110123456789", "sole_holder_step_up": {"assertion": "b"}, "step_up": null}],
    });
    let mut stored = request.clone();
    without_proofs(&mut request);
    assert_eq!(
        request,
        json!({"rrn": "9001011234567", "requires_step_up": true, "items": [{"account_number": "110123456789"}]})
    );
    for_storage(&mut stored);
    assert_eq!(stored, json!({"requires_step_up": true, "items": [{}]}));
}
