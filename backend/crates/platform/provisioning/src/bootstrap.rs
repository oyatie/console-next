mod birth_date;
mod cold_start;
mod consume;
mod further_phone;
mod issue;
mod issue_tx;
mod redeem;
mod reset;
mod token;

pub use further_phone::adds_further_phone_tx;
pub use issue::FirstCodeLife;
pub(crate) use issue::{ONE_DAY, work_ends_at_tx};
pub(crate) use issue_tx::*;
pub(crate) use token::*;
pub use token::{OTP_ALPHABET, OTP_GROUP_LEN, OTP_LEN, OtpHmacKey, bootstrap_otp_pattern};

use crate::ProvisioningError;
use console_kernel_core::OrgId;
use console_platform_auth::RefreshSuccessorKey;
use secrecy::{ExposeSecret, SecretString};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone)]
pub struct BootstrapToken(SecretString);

impl std::fmt::Debug for BootstrapToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BootstrapToken([REDACTED])")
    }
}

impl PartialEq for BootstrapToken {
    fn eq(&self, other: &Self) -> bool {
        aws_lc_rs::constant_time::verify_slices_are_equal(
            self.0.expose_secret().as_bytes(),
            other.0.expose_secret().as_bytes(),
        )
        .is_ok()
    }
}

impl Eq for BootstrapToken {}

impl BootstrapToken {
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.expose_secret()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootstrapCredentialIssue {
    pub credential_id: Uuid,
    pub user_id: Uuid,
    pub token: BootstrapToken,
    pub expires_at: OffsetDateTime,
    /// The person types their birth date beside this code.
    pub asks_birth_date: bool,
    /// The code opens nothing before.
    pub starts_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone)]
#[cfg_attr(debug_assertions, derive(Default))]
pub struct BootstrapCredentialStore {
    hmac_key: Option<OtpHmacKey>,
}

impl BootstrapCredentialStore {
    #[must_use]
    pub const fn new(hmac_key: OtpHmacKey) -> Self {
        Self {
            hmac_key: Some(hmac_key),
        }
    }

    #[must_use]
    pub const fn unconfigured() -> Self {
        Self { hmac_key: None }
    }

    pub(crate) fn resolve_hmac_key(&self) -> Result<OtpHmacKey, ProvisioningError> {
        if let Some(ref key) = self.hmac_key {
            return Ok(key.clone());
        }
        #[cfg(debug_assertions)]
        {
            OtpHmacKey::try_dev_process_key()
        }
        #[cfg(not(debug_assertions))]
        {
            Err(ProvisioningError::Conflict(
                "CONSOLE_OTP_HMAC_KEY is required in non-development builds".to_owned(),
            ))
        }
    }

    /// The key refresh successors derive under: the OTP pepper is the server-held
    /// secret every api host already requires. Its active key only, never `_PREV`.
    pub fn refresh_successor_key(&self) -> Result<RefreshSuccessorKey, ProvisioningError> {
        let key = self.resolve_hmac_key()?;
        Ok(RefreshSuccessorKey::derive(key.active_secret_bytes()))
    }

    #[cfg(any(test, debug_assertions))]
    pub fn hash_otp_for_test(&self, otp: &str) -> Result<Vec<u8>, ProvisioningError> {
        Ok(hash_otp_v2(&self.resolve_hmac_key()?, otp))
    }
}

/// Outcome of a successful OTP first sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtpRedemption {
    /// The pre-provisioned user the OTP belonged to; the caller mints a session
    /// for this user.
    pub user_id: Uuid,
    /// The tenant the redeemed credential belongs to, resolved from the token
    /// hash BEFORE the RLS-gated read. The caller arms the GUC with it to load
    /// the user and mint the session, since the OTP redeem route runs before the
    /// tenant middleware.
    pub org_id: OrgId,
    /// True when the user has no registered passkey yet, so the frontend should
    /// force passkey enrollment during initial settings.
    pub requires_passkey_setup: bool,
    pub expires_at: OffsetDateTime,
    pub reusable: bool,
    /// Exact row and immutable provenance read under the source lock. Version 0
    /// retains NULL provenance; callers must not upgrade it by inference.
    pub source: OtpSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtpSource {
    pub credential_id: Uuid,
    pub issuance_version: i16,
    pub issued_generation: Option<i64>,
    pub issuance_purpose: Option<String>,
    pub source_operation_id: Option<Uuid>,
}
