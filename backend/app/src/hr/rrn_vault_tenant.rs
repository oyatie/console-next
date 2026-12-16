// SPDX-License-Identifier: LicenseRef-Proprietary
//! Per-tenant DEK store resolution for the HR RRN vault.

use std::sync::Arc;

use console_comms_credential_cipher::EnvelopeCredentialCipher;
use console_hr_domain::import::rrn_value::{RrnVault, VaultError};
use console_kernel_core::OrgId;
use console_platform_crypto::{BlindIndexKeyring, TenantDekMode, TenantKeyScope};
use console_platform_db::tenant_keys::PgTenantKeyStore;
use sqlx::PgPool;
use uuid::Uuid;

use crate::hr::rrn_vault::{
    EnvRrnVault, HMAC_KEY_ENV, HMAC_KEYRING_ENV, KEYRING_ENV, MASTER_KEY_ENV,
};

pub(crate) fn from_owned_values(
    keyring: Option<String>,
    master: Option<String>,
    hmac_keyring: Option<String>,
    hmac: Option<String>,
) -> Result<Option<EnvRrnVault>, String> {
    let cipher = EnvelopeCredentialCipher::from_owned_env_values(keyring, master)
        .map_err(|_| format!("{MASTER_KEY_ENV}/{KEYRING_ENV} is invalid"))?;
    let hmac_ring = BlindIndexKeyring::from_owned_env_values(hmac_keyring, hmac)
        .map_err(|_| format!("{HMAC_KEY_ENV}/{HMAC_KEYRING_ENV} is invalid"))?;
    match (cipher, hmac_ring) {
        (None, None) => Ok(None),
        (Some(cipher), Some(hmac_ring)) => Ok(Some(EnvRrnVault::from_parts(cipher, hmac_ring))),
        _ => Err(format!(
            "set both {MASTER_KEY_ENV}/{KEYRING_ENV} and {HMAC_KEY_ENV}/{HMAC_KEYRING_ENV}, or neither"
        )),
    }
}

pub(crate) fn new_tenant_keys_from_env() -> Arc<PgTenantKeyStore> {
    let mode = match TenantDekMode::from_env() {
        Ok(mode) => mode,
        Err(_) => {
            tracing::warn!("invalid CONSOLE_TENANT_DEK_MODE value; defaulting to active");
            TenantDekMode::Active
        }
    };
    Arc::new(PgTenantKeyStore::new(mode))
}

pub(crate) fn from_env_logged_for_pool(pool: PgPool) -> Option<Arc<dyn RrnVault>> {
    match EnvRrnVault::from_env() {
        Ok(Some(vault)) => Some(Arc::new(
            vault.with_tenant_keys(pool, new_tenant_keys_from_env()),
        )),
        Ok(None) => {
            tracing::info!(
                "{KEYRING_ENV}/{MASTER_KEY_ENV} and {HMAC_KEYRING_ENV}/{HMAC_KEY_ENV} unset: imports keep \
                 no registration numbers and refuse the dry run (503 import_rrn_unavailable); reveal answers 503"
            );
            None
        }
        Err(message) => {
            tracing::error!("{message}: RRN handling is off");
            None
        }
    }
}

/// Whether the RRN vault lets `/readyz` answer ready: always without `CONSOLE_REQUIRE_RRN_VAULT`;
/// with it, only when the vault's keys loaded. A refusal is logged at error with the reason, which
/// names the variables but never their values; the public readiness answer names neither.
pub(crate) fn required_vault_ready(
    required: bool,
    vault: impl FnOnce() -> Result<Option<EnvRrnVault>, String>,
) -> bool {
    if !required {
        return true;
    }
    let reason = match vault() {
        Ok(Some(_)) => return true,
        Ok(None) => format!(
            "{KEYRING_ENV}/{MASTER_KEY_ENV} and {HMAC_KEYRING_ENV}/{HMAC_KEY_ENV} are unset"
        ),
        Err(message) => message,
    };
    tracing::error!("CONSOLE_REQUIRE_RRN_VAULT is set but {reason}: /readyz answers 503");
    false
}

pub(super) async fn scoped_for_org(
    vault: &EnvRrnVault,
    org: Uuid,
) -> Result<Option<Arc<dyn RrnVault>>, VaultError> {
    let Some((pool, store)) = vault.tenant_keys() else {
        return Ok(None);
    };
    let kms = store
        .load_scope_for_org(
            pool,
            OrgId::from_uuid(org),
            TenantKeyScope::Rrn,
            Arc::clone(vault.cipher_ref().kms_provider()),
        )
        .await
        .map_err(|_| VaultError)?;
    Ok(Some(Arc::new(vault.with_tenant_kms(Arc::new(kms)))))
}

pub(super) async fn target_kek_for_org(
    vault: &EnvRrnVault,
    org: Uuid,
) -> Result<Option<String>, VaultError> {
    let Some((pool, store)) = vault.tenant_keys() else {
        return Ok(vault.active_kek_id().map(str::to_owned));
    };
    store
        .active_target_kek_for_org(
            pool,
            OrgId::from_uuid(org),
            TenantKeyScope::Rrn,
            vault.cipher_ref().kms_provider().as_ref(),
        )
        .await
        .map_err(|_| VaultError)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use base64::Engine as _;

    use super::{from_owned_values, required_vault_ready};

    fn loaded() -> Result<Option<crate::hr::rrn_vault::EnvRrnVault>, String> {
        let key = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
        from_owned_values(None, Some(key.clone()), None, Some(key))
    }

    #[test]
    fn a_required_vault_is_ready_only_when_its_keys_load() {
        assert!(loaded().unwrap().is_some(), "the fixture keys load");
        assert!(required_vault_ready(true, loaded));
        assert!(
            !required_vault_ready(true, || Ok(None)),
            "required with no keys"
        );
        assert!(
            !required_vault_ready(true, || Err("invalid".to_owned())),
            "required with bad keys"
        );
    }

    #[test]
    fn without_the_flag_the_keys_are_not_read_and_readiness_is_unchanged() {
        assert!(required_vault_ready(false, || panic!(
            "read the keys without the flag"
        )));
    }
}
