// SPDX-License-Identifier: LicenseRef-Proprietary
use super::DEFAULT_REQUEST_BODY_BYTES;
use serde_json::Value;

pub(super) fn for_body(bytes: &[u8]) -> Vec<u8> {
    // Only multipart routes accept more than the JSON allowance. Their
    // idempotency key binds the wire bytes, including the multipart boundary.
    if bytes.len() > DEFAULT_REQUEST_BODY_BYTES {
        return bytes.to_vec();
    }
    let Ok(mut body) = serde_json::from_slice::<Value>(bytes) else {
        return bytes.to_vec();
    };
    if let Some(object) = body.as_object_mut() {
        object.remove("step_up");
    }
    body.sort_all_objects();
    serde_json::to_vec(&body).unwrap_or_else(|_| bytes.to_vec())
}

#[cfg(test)]
mod tests {
    #[test]
    fn fingerprint_ignores_proof_but_binds_actual_inputs() {
        assert_eq!(
            super::for_body(br#"{"a":1,"step_up":{"ceremony_id":"old"}}"#),
            super::for_body(br#"{"step_up":{"ceremony_id":"new"},"a":1}"#)
        );
        assert_ne!(
            super::for_body(br#"{"a":1}"#),
            super::for_body(br#"{"a":2}"#)
        );
    }

    #[test]
    fn upload_sized_command_bodies_keep_their_wire_fingerprint() {
        let mut bytes = br#"{ "x": 1 }"#.to_vec();
        bytes.resize(super::DEFAULT_REQUEST_BODY_BYTES + 1, b' ');
        assert!(super::for_body(&bytes) == bytes);
    }
}
