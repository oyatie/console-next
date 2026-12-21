// SPDX-License-Identifier: LicenseRef-Proprietary
//! The request fingerprint keyring, installed before the API or the worker admits a write.

use crate::coldstart_guard::BuildProfile;
use crate::error::AppError;
use console_platform_crypto::BlindIndexKeyring;
use console_platform_db::request_fingerprint::{KEYRING_ENV, install};

/// A release process with a database refuses to start without the keyring: no unkeyed fallback.
/// A development build without one keeps a process-random key (the database crate's default).
pub(crate) fn install_keyring(
    keyring: Option<String>,
    has_database: bool,
    profile: BuildProfile,
) -> Result<(), AppError> {
    let Some(keyring) = keyring else {
        if profile == BuildProfile::NonDevelopment && has_database {
            return Err(AppError::Config(format!(
                "{KEYRING_ENV} is required in non-development builds"
            )));
        }
        tracing::warn!(
            "{KEYRING_ENV} unset: request fingerprints use an ephemeral development key"
        );
        return Ok(());
    };
    let keyring = BlindIndexKeyring::from_keyring_json(&keyring)
        .map_err(|_| AppError::Config(format!("{KEYRING_ENV} is invalid")))?;
    install(keyring).map_err(|message| AppError::Config(format!("{KEYRING_ENV}: {message}")))
}

#[cfg(test)]
mod tests {
    use super::{BuildProfile, install_keyring};

    #[test]
    fn a_release_process_with_a_database_refuses_to_start_without_a_valid_keyring() {
        let refused = install_keyring(None, true, BuildProfile::NonDevelopment).unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("CONSOLE_REQUEST_FINGERPRINT_KEYRING")
        );
        assert!(install_keyring(None, false, BuildProfile::NonDevelopment).is_ok());
        assert!(install_keyring(None, true, BuildProfile::Development).is_ok());
        let unkeyed = r#"{"active":1,"keys":{"1":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}}"#;
        assert!(install_keyring(Some(unkeyed.into()), true, BuildProfile::NonDevelopment).is_err());
        assert!(install_keyring(Some("{}".into()), true, BuildProfile::NonDevelopment).is_err());
    }
}
