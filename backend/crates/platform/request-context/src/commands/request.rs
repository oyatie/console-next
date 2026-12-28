// SPDX-License-Identifier: LicenseRef-Proprietary
use console_platform_db::idempotency::validate_idempotency_key;
use http::{HeaderMap, HeaderValue};
use serde_json::Value;
use uuid::Uuid;

pub fn fingerprint(bytes: &[u8]) -> Vec<u8> {
    // Only an upload route admits more; parsing an upload-sized body would cost many times its size.
    if bytes.len() > crate::DEFAULT_REQUEST_BODY_BYTES {
        return bytes.to_vec();
    }
    let Ok(mut body) = serde_json::from_slice::<Value>(bytes) else {
        return bytes.to_vec();
    };
    redact(&mut body);
    body.sort_all_objects();
    serde_json::to_vec(&body).unwrap_or_else(|_| bytes.to_vec())
}

/// Drop every passkey proof, and keep only the last four digits of an account number: the stored
/// fingerprint is an unkeyed digest, and the clear last four leave too few digits unknown.
fn redact(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.remove("step_up");
            if let Some(number) = object.get_mut("account_number") {
                // Any JSON value, a number included, keeps only its last four digits.
                let text = match number.take() {
                    Value::String(text) => text,
                    other => other.to_string(),
                };
                let digits: Vec<char> = text.chars().filter(char::is_ascii_digit).collect();
                *number = Value::String(digits[digits.len().saturating_sub(4)..].iter().collect());
            }
            object.values_mut().for_each(redact);
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

/// The command's key. The handler parses the key this layer compares as text: both read one spelling.
pub(super) fn one_spelling(headers: &mut HeaderMap) -> Option<String> {
    let sent = headers.get("idempotency-key")?.to_str().ok()?;
    let key = validate_idempotency_key(Some(sent)).ok()?;
    headers.insert("idempotency-key", HeaderValue::from_str(&key).ok()?);
    Some(key)
}

pub(super) fn target(path: &str) -> Option<(String, String, Option<Uuid>)> {
    let parts: Vec<_> = path.split('/').filter(|s| !s.is_empty()).collect();
    let (kind, id) = match parts.as_slice() {
        ["api", "v1", "employees", id, ..] => ("employee", *id),
        ["api", "v1", "legal-entities", id, ..] => ("legal_entity", *id),
        ["api", "v1", "workplaces", id, ..] => ("workplace", *id),
        ["api", "v1", "org-units", id, ..] => ("org_unit", *id),
        ["api", "v1", "business-registrations", id, ..] => ("business_registration", *id),
        ["api", "v1", "org-changes", id, ..] => ("org_change_request", *id),
        _ => return None,
    };
    Uuid::parse_str(id).ok()?;
    Some((kind.into(), id.into(), None))
}
