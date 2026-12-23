// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use super::{LEGACY_WINDOW, for_storage, keyed, keyed_in, matches, matches_in, without_proofs};
use console_platform_crypto::BlindIndexKeyring;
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
    let check = |org, input: &[u8], stored: &str, version, at| {
        matches(org, TABLE, input, stored, version, at).unwrap()
    };
    assert_eq!(check(org, input, &digest, Some(version), now), Some(true));
    let changed = br#"{"rrn":"9001011234569"}"#;
    assert_eq!(
        check(org, changed, &digest, Some(version), now),
        Some(false)
    );
    assert_eq!(
        check(other, input, &digest, Some(version), now),
        Some(false)
    );
    assert_eq!(
        check(org, input, &digest, Some(99), now),
        None,
        "a key this server lacks tells nothing"
    );
    assert_eq!(
        check(org, input, &digest, Some(1), now),
        Some(false),
        "unkeyed versions are not keys"
    );
}

#[test]
fn an_unkeyed_digest_matches_only_inside_its_window() {
    let org = Uuid::new_v4();
    let input = br#"{"value":"legacy"}"#;
    let legacy = hex::encode(Sha256::digest(input));
    let now = OffsetDateTime::now_utc();
    let check = |input: &[u8], at| matches(org, TABLE, input, &legacy, None, at).unwrap();
    assert_eq!(check(input, now - Duration::minutes(5)), Some(true));
    assert_eq!(check(b"{}", now), Some(false));
    let expired = now - LEGACY_WINDOW - Duration::seconds(1);
    assert_eq!(check(input, expired), Some(false));
}

#[test]
fn envelopes_leave_at_any_depth_and_secrets_leave_only_stored_copies() {
    let mut request = json!({
        "rrn": "9001011234567",
        "requires_step_up": true,
        "step_up": {"assertion": {"signature": "a"}},
        "items": [{"account_number": "110123456789", "sole_holder_step_up": {"assertion": "b"}, "step_up": null, "stepUp": {"assertion": "c"}}],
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

fn ring(active: i16, versions: &[i16]) -> BlindIndexKeyring {
    let keys = versions
        .iter()
        .map(|v| {
            format!(
                r#""{v}":"{}""#,
                ["AQ", "Ag", "Aw"][*v as usize - 2].repeat(21) + "A="
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    BlindIndexKeyring::from_keyring_json(&format!(r#"{{"active":{active},"keys":{{{keys}}}}}"#))
        .unwrap()
}

#[test]
fn a_rotated_keyring_matches_under_the_stored_version_until_that_version_is_removed() {
    let (org, input) = (Uuid::new_v4(), br#"{"account_number":"110123456789"}"#);
    let now = OffsetDateTime::now_utc();
    let (stored, version) = keyed_in(&ring(2, &[2]), org, TABLE, input).unwrap();
    assert_eq!(version, 2);
    let rotated = ring(3, &[2, 3]);
    assert_eq!(
        keyed_in(&rotated, org, TABLE, input).unwrap().1,
        3,
        "writes use the active key"
    );
    assert_ne!(keyed_in(&rotated, org, TABLE, input).unwrap().0, stored);
    let check = |ring| matches_in(ring, org, TABLE, input, &stored, Some(2), now);
    assert_eq!(check(&rotated), Some(true));
    assert_eq!(check(&ring(3, &[3])), None);
}
