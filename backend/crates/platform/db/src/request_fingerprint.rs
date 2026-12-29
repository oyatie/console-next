// SPDX-License-Identifier: LicenseRef-Proprietary
//! Request fingerprints are HMAC-SHA-256 under a server-held, tenant-bound keyring, so a stored
//! fingerprint of a body that carries a short secret (a registration or account number) cannot be
//! searched offline. The key version is stored beside each fingerprint, so a rotated ring still
//! matches what an older key wrote. One sanitizer decides what a fingerprint and a stored copy omit.
use std::sync::OnceLock;

use aws_lc_rs::constant_time::verify_slices_are_equal;
use console_platform_crypto::{BlindIndexContext, BlindIndexKeyring};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::DbError;

/// `{"active":2,"keys":{"2":"<base64 of 32 bytes>"}}`; versions start at 2 (tenant-bound subkeys).
pub const KEYRING_ENV: &str = "CONSOLE_REQUEST_FINGERPRINT_KEYRING";
/// An unkeyed digest an older binary wrote matches its retry this long, and never after.
pub const LEGACY_WINDOW: Duration = Duration::days(1);
/// Held only sealed; never kept in a stored copy of a request or a result.
const SECRET_FIELDS: &[&str] = &["rrn", "account_number"];

static KEYRING: OnceLock<BlindIndexKeyring> = OnceLock::new();

/// Installs the process keyring once, before the first command is admitted.
///
/// # Errors
/// When the active version is below 2, or a keyring is already installed.
pub fn install(keyring: BlindIndexKeyring) -> Result<(), &'static str> {
    if keyring.active_version() < 2 {
        return Err("the request fingerprint keyring's active version must be 2 or above");
    }
    KEYRING
        .set(keyring)
        .map_err(|_| "a request fingerprint keyring is already installed")
}

fn keyring() -> Result<&'static BlindIndexKeyring, DbError> {
    let installed = KEYRING.get();
    #[cfg(debug_assertions)]
    let installed = installed.or_else(|| {
        let _ = KEYRING.set(development_keyring()?);
        KEYRING.get()
    });
    installed.ok_or_else(|| {
        DbError::Sqlx(sqlx::Error::Configuration(
            format!("{KEYRING_ENV} is not installed").into(),
        ))
    })
}

/// A process-random key when none was installed; compiled out of release builds.
#[cfg(debug_assertions)]
fn development_keyring() -> Option<BlindIndexKeyring> {
    use base64::Engine as _;
    let mut key = [0u8; 32];
    aws_lc_rs::rand::fill(&mut key).ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(key);
    BlindIndexKeyring::from_keyring_json(&format!(r#"{{"active":2,"keys":{{"2":"{encoded}"}}}}"#))
        .ok()
}

fn context(org: Uuid, table: &'static str) -> BlindIndexContext<'static> {
    BlindIndexContext {
        org_id: org,
        table,
        field: "request_fingerprint",
    }
}

/// The hex fingerprint of `input` for `org`'s rows of `table`, and the key version that made it.
///
/// # Errors
/// When no keyring is installed.
pub fn keyed(org: Uuid, table: &'static str, input: &[u8]) -> Result<(String, i16), DbError> {
    keyed_in(keyring()?, org, table, input)
        .ok_or_else(|| DbError::Sqlx(sqlx::Error::Protocol("request fingerprint failed".into())))
}

fn keyed_in(
    keyring: &BlindIndexKeyring,
    org: Uuid,
    table: &'static str,
    input: &[u8],
) -> Option<(String, i16)> {
    let (version, digest) = keyring.compute_active(context(org, table), input).ok()?;
    Some((hex::encode(digest), version))
}

/// Whether `stored` was taken from `input`: under its own key version, or, with no version, as the
/// unkeyed digest an older binary wrote, inside [`LEGACY_WINDOW`]. `None` when this server lacks the
/// version's key: it cannot tell a retry from another request, so neither may run again. Compared in
/// constant time.
///
/// # Errors
/// When no keyring is installed.
pub fn matches(
    org: Uuid,
    table: &'static str,
    input: &[u8],
    stored: &str,
    version: Option<i16>,
    created_at: OffsetDateTime,
) -> Result<Option<bool>, DbError> {
    Ok(matches_in(
        keyring()?,
        org,
        table,
        input,
        stored,
        version,
        created_at,
    ))
}

fn matches_in(
    keyring: &BlindIndexKeyring,
    org: Uuid,
    table: &'static str,
    input: &[u8],
    stored: &str,
    version: Option<i16>,
    created_at: OffsetDateTime,
) -> Option<bool> {
    let expected = match version {
        Some(version) if version >= 2 => hex::encode(
            keyring
                .compute_for_version(version, context(org, table), input)
                .ok()?,
        ),
        None if OffsetDateTime::now_utc() - created_at < LEGACY_WINDOW => {
            hex::encode(Sha256::digest(input))
        }
        _ => return Some(false),
    };
    Some(verify_slices_are_equal(expected.as_bytes(), stored.as_bytes()).is_ok())
}

/// Removes passkey step-up envelopes (`step_up`, `stepUp` or a name ending in either, as objects)
/// at any depth: proof that the person was present, not what they asked for, so a retry with a
/// fresh ceremony still matches.
pub fn without_proofs(value: &mut Value) {
    strip(value, &[]);
}

/// [`without_proofs`], and the secret fields too: for every stored copy of a request or a result.
pub fn for_storage(value: &mut Value) {
    strip(value, SECRET_FIELDS);
}

fn strip(value: &mut Value, secrets: &[&str]) {
    match value {
        Value::Object(map) => {
            map.retain(|key, field| {
                let named = ["step_up", "stepUp"].contains(&key.as_str())
                    || key.ends_with("_step_up")
                    || key.ends_with("StepUp");
                let envelope = named && (field.is_object() || field.is_null());
                !envelope && !secrets.contains(&key.as_str())
            });
            map.values_mut().for_each(|field| strip(field, secrets));
        }
        Value::Array(items) => items.iter_mut().for_each(|item| strip(item, secrets)),
        _ => {}
    }
}

#[cfg(test)]
#[path = "request_fingerprint_tests.rs"]
mod tests;
