// SPDX-License-Identifier: LicenseRef-Proprietary
//! The request fingerprint keyring, installed before the API or the worker admits a write.

use crate::coldstart_guard::BuildProfile;
use crate::error::AppError;
use console_platform_crypto::BlindIndexKeyring;
use console_platform_db::request_fingerprint::{KEYRING_ENV, install};

/// Base64 of 32 bytes: a ring of one key, for a host whose env file cannot carry a JSON keyring.
pub(crate) const KEY_ENV: &str = "CONSOLE_REQUEST_FINGERPRINT_KEY";

/// A release process with a database refuses to start without a key: no unkeyed fallback.
/// A development build without one keeps a process-random key (the database crate's default).
pub(crate) fn install_keyring(
    keyring: Option<String>,
    key: Option<String>,
    has_database: bool,
    profile: BuildProfile,
) -> Result<(), AppError> {
    let Some(keyring) = configured(keyring, key)? else {
        if profile == BuildProfile::NonDevelopment && has_database {
            return Err(AppError::Config(format!(
                "{KEYRING_ENV} or {KEY_ENV} is required in non-development builds"
            )));
        }
        tracing::warn!(
            "{KEYRING_ENV} and {KEY_ENV} unset: request fingerprints use an ephemeral development key"
        );
        return Ok(());
    };
    install(keyring).map_err(|message| AppError::Config(format!("{KEYRING_ENV}: {message}")))
}

/// The keyring, else the single key under version 2. With both set the keyring decides and the key
/// is only checked, as for the registration-number blind index.
fn configured(
    keyring: Option<String>,
    key: Option<String>,
) -> Result<Option<BlindIndexKeyring>, AppError> {
    BlindIndexKeyring::from_owned_env_values(keyring, key)
        .map_err(|_| AppError::Config(format!("{KEYRING_ENV} or {KEY_ENV} is invalid")))
}

#[cfg(test)]
mod tests {
    use super::{BuildProfile, configured, install_keyring};
    use console_platform_crypto::BlindIndexContext;
    use uuid::Uuid;

    /// 32 bytes of 1 and 32 bytes of 2.
    const KEY: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
    const NEXT: &str = "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=";

    #[test]
    fn a_release_process_with_a_database_refuses_to_start_without_a_valid_keyring() {
        let refused = install_keyring(None, None, true, BuildProfile::NonDevelopment).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "configuration error: CONSOLE_REQUEST_FINGERPRINT_KEYRING or \
             CONSOLE_REQUEST_FINGERPRINT_KEY is required in non-development builds"
        );
        assert!(install_keyring(None, None, false, BuildProfile::NonDevelopment).is_ok());
        assert!(install_keyring(None, None, true, BuildProfile::Development).is_ok());
        let unkeyed = r#"{"active":1,"keys":{"1":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}}"#;
        for refused in [unkeyed, "{}"] {
            assert!(
                install_keyring(
                    Some(refused.into()),
                    None,
                    true,
                    BuildProfile::NonDevelopment
                )
                .is_err()
            );
        }
    }

    /// The rotation from the single key: a keyring that keeps its bytes under version 2 still
    /// matches what the single key wrote, whether or not the single key is still set beside it.
    #[test]
    fn a_single_key_is_version_2_and_a_keyring_that_keeps_it_wins() {
        let digest = |ring: &super::BlindIndexKeyring| {
            let context = BlindIndexContext {
                org_id: Uuid::nil(),
                table: "command_outcomes",
                field: "request_fingerprint",
            };
            ring.compute_for_version(2, context, b"request").unwrap()
        };
        let single = configured(None, Some(KEY.into())).unwrap().unwrap();
        assert_eq!(single.active_version(), 2);
        let keyring = format!(r#"{{"active":3,"keys":{{"2":"{KEY}","3":"{NEXT}"}}}}"#);
        for beside in [None, Some(KEY.to_owned())] {
            let rotated = configured(Some(keyring.clone()), beside).unwrap().unwrap();
            assert_eq!(rotated.active_version(), 3);
            assert_eq!(digest(&rotated), digest(&single));
        }
    }

    #[test]
    fn an_invalid_single_key_refuses_to_start_and_is_never_printed() {
        let keyring = format!(r#"{{"active":2,"keys":{{"2":"{NEXT}"}}}}"#);
        for bad in ["", "AQEBAQEBAQEB", "not-base64-at-all", &KEY.repeat(2)] {
            for keyring in [None, Some(keyring.clone())] {
                let refused =
                    install_keyring(keyring, Some(bad.into()), true, BuildProfile::Development)
                        .unwrap_err()
                        .to_string();
                assert!(
                    refused.contains("CONSOLE_REQUEST_FINGERPRINT_KEY "),
                    "{refused}"
                );
                assert!(bad.is_empty() || !refused.contains(bad), "{refused}");
            }
        }
    }
}
