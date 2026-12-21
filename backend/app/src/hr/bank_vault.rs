// SPDX-License-Identifier: LicenseRef-Proprietary
//! Salary bank account numbers sealed with the registration-number vault's envelope cipher and
//! tenant keys, under their own binding: the tenant, the employee and the field, so neither a
//! registration number nor another employee's account opens as this one.

use console_comms_credential_cipher::{Aad, CredentialCipher, SealedCredential};
use console_hr_domain::import::rrn_value::VaultError;
use console_hr_domain::personal::bank_account::{AccountNumber, AccountVault, SealedAccount};
use uuid::Uuid;

use crate::hr::rrn_vault::EnvRrnVault;

const FIELD: &str = "bank_account_number";

fn credential(sealed: &SealedAccount) -> SealedCredential {
    SealedCredential {
        ciphertext: sealed.ciphertext.clone(),
        nonce: sealed.nonce.clone(),
        dek_wrapped: sealed.dek_wrapped.clone(),
        dek_nonce: sealed.dek_nonce.clone(),
        key_version: sealed.key_version,
        alg_id: sealed.alg_id.clone(),
        kek_id: sealed.kek_id.clone(),
        msg_id: sealed.msg_id.clone(),
        commitment_tag: sealed.commitment_tag.clone(),
    }
}

fn account(sealed: SealedCredential) -> SealedAccount {
    SealedAccount {
        ciphertext: sealed.ciphertext,
        nonce: sealed.nonce,
        dek_wrapped: sealed.dek_wrapped,
        dek_nonce: sealed.dek_nonce,
        key_version: sealed.key_version,
        alg_id: sealed.alg_id,
        kek_id: sealed.kek_id,
        msg_id: sealed.msg_id,
        commitment_tag: sealed.commitment_tag,
    }
}

impl AccountVault for EnvRrnVault {
    fn seal_account(
        &self,
        org: Uuid,
        employee: Uuid,
        number: &AccountNumber,
    ) -> Result<SealedAccount, VaultError> {
        let (org, employee) = (org.to_string(), employee.to_string());
        let aad = Aad {
            org_id: &org,
            account_id: &employee,
            field: FIELD,
        };
        self.cipher_ref()
            .encrypt(number.digits().as_bytes(), aad)
            .map(account)
            .map_err(|_| VaultError)
    }

    fn open_account(
        &self,
        org: Uuid,
        employee: Uuid,
        sealed: &SealedAccount,
    ) -> Result<AccountNumber, VaultError> {
        let (org, employee) = (org.to_string(), employee.to_string());
        let aad = Aad {
            org_id: &org,
            account_id: &employee,
            field: FIELD,
        };
        self.cipher_ref()
            .open_with(&credential(sealed), aad, |plain| {
                let text = std::str::from_utf8(plain).map_err(|_| VaultError)?;
                AccountNumber::from_opened(text).map_err(|_| VaultError)
            })
            .map_err(|_| VaultError)?
    }

    fn reseal_account(
        &self,
        org: Uuid,
        employee: Uuid,
        sealed: &SealedAccount,
    ) -> Result<SealedAccount, VaultError> {
        let (org, employee) = (org.to_string(), employee.to_string());
        let aad = Aad {
            org_id: &org,
            account_id: &employee,
            field: FIELD,
        };
        self.cipher_ref()
            .reseal(&credential(sealed), aad)
            .map(account)
            .map_err(|_| VaultError)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use base64::Engine as _;
    use console_hr_domain::import::rrn_value::RrnVault;

    use super::*;

    fn vault() -> EnvRrnVault {
        let key = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
        EnvRrnVault::from_owned_values(None, Some(key.clone()), None, Some(key))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_sealed_account_opens_only_for_its_tenant_and_employee() {
        let vault = vault();
        let accounts = vault.accounts().unwrap();
        let (org, employee) = (Uuid::new_v4(), Uuid::new_v4());
        let number = AccountNumber::parse("110-123-456789").unwrap();
        let sealed = accounts.seal_account(org, employee, &number).unwrap();
        assert!(
            !sealed.ciphertext.windows(12).any(|w| w == b"110123456789"),
            "the ciphertext must not carry the digits"
        );
        assert_eq!(
            accounts.open_account(org, employee, &sealed).unwrap(),
            number
        );
        assert!(accounts.open_account(org, Uuid::new_v4(), &sealed).is_err());
        assert!(
            accounts
                .open_account(Uuid::new_v4(), employee, &sealed)
                .is_err()
        );
        let fresh = accounts.reseal_account(org, employee, &sealed).unwrap();
        assert_ne!(fresh.ciphertext, sealed.ciphertext);
        assert_eq!(
            accounts.open_account(org, employee, &fresh).unwrap(),
            number
        );
    }
}
