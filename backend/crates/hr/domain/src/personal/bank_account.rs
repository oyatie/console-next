// SPDX-License-Identifier: LicenseRef-Proprietary
//! A salary bank account: the bank's three-digit standard code, the account number and the
//! holder's name. The number is digits only, is sealed by the vault before it is stored, and is
//! shown only as its bank and last four digits unless revealed. `Debug` is redacted.
//!
//! A code is checked for its shape only, since a new bank is not on the bundled list yet
//! (`console_refdata_domain::bank`), and a number for digits and a length any bank issues.
// shortcut: no per-bank length rule, as no sourced table exists here; add one when a bank publishes it.

use console_kernel_core::KernelError;
use uuid::Uuid;

use crate::import::rrn_value::VaultError;

/// A sane account number length.
const MIN_DIGITS: usize = 8;
const MAX_DIGITS: usize = 16;
const MAX_HOLDER_CHARS: usize = 100;
const MAX_BANK_NAME_CHARS: usize = 40;

/// An account number that passed [`AccountNumber::parse`] for its bank.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountNumber(String);

impl std::fmt::Debug for AccountNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccountNumber([redacted])")
    }
}

/// A three-digit standard bank code.
///
/// # Errors
/// `bank_code_invalid` for anything else.
pub fn bank_code(text: &str) -> Result<String, KernelError> {
    let code = text.trim();
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()) {
        Ok(code.to_owned())
    } else {
        Err(
            KernelError::validation("the bank code must be three digits")
                .with_code("bank_code_invalid")
                .with_field("bank_code"),
        )
    }
}

impl AccountNumber {
    /// The number as people write it: hyphens, spaces and full-width digits allowed.
    ///
    /// # Errors
    /// `account_number_invalid` for anything but digits, or a length no bank issues. The message
    /// never echoes the input.
    pub fn parse(text: &str) -> Result<Self, KernelError> {
        let digits: String = crate::import::rrn_value::number_text(text)
            .chars()
            .filter(|c| *c != '-')
            .collect();
        if !(MIN_DIGITS..=MAX_DIGITS).contains(&digits.len())
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(
                KernelError::validation("the account number must be 8 to 16 digits")
                    .with_code("account_number_invalid")
                    .with_field("account_number"),
            );
        }
        Ok(Self(digits))
    }

    /// Rebuild from the vault's opened plaintext.
    ///
    /// # Errors
    /// `account_number_invalid` when the plaintext is not a digit string of a sane length.
    pub fn from_opened(digits: &str) -> Result<Self, KernelError> {
        if (MIN_DIGITS..=MAX_DIGITS).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_digit())
        {
            Ok(Self(digits.to_owned()))
        } else {
            Err(
                KernelError::validation("the sealed account number is not digits")
                    .with_code("account_number_invalid"),
            )
        }
    }

    /// The digits (for the vault and the transfer file only).
    #[must_use]
    pub fn digits(&self) -> &str {
        &self.0
    }

    /// The last four digits, the only part shown without a reveal.
    #[must_use]
    pub fn last4(&self) -> &str {
        &self.0[self.0.len() - 4..]
    }
}

/// The bank's name as entered beside its code, trimmed.
///
/// # Errors
/// `bank_name_invalid` when empty or longer than 40 characters.
pub fn bank_name(text: &str) -> Result<String, KernelError> {
    let name = text.trim();
    if name.is_empty() || name.chars().count() > MAX_BANK_NAME_CHARS {
        return Err(KernelError::validation("the bank name is required")
            .with_code("bank_name_invalid")
            .with_field("bank_name"));
    }
    Ok(name.to_owned())
}

/// A sealed account number as stored: the envelope alone, bound to its tenant and employee.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedAccount {
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub dek_wrapped: Vec<u8>,
    pub dek_nonce: Vec<u8>,
    pub key_version: i16,
    pub alg_id: Option<String>,
    pub kek_id: Option<String>,
    pub msg_id: Option<Vec<u8>>,
    pub commitment_tag: Option<Vec<u8>>,
}

impl std::fmt::Debug for SealedAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SealedAccount(v{}, {:?})", self.key_version, self.kek_id)
    }
}

/// Seals and opens account numbers with the shell's keys, bound to the tenant and the employee,
/// so a sealed number moved to another person's row does not open.
pub trait AccountVault: Send + Sync {
    /// # Errors
    /// [`VaultError`] when sealing fails.
    fn seal_account(
        &self,
        org: Uuid,
        employee: Uuid,
        number: &AccountNumber,
    ) -> Result<SealedAccount, VaultError>;

    /// # Errors
    /// [`VaultError`] when the envelope does not open for this tenant and employee.
    fn open_account(
        &self,
        org: Uuid,
        employee: Uuid,
        sealed: &SealedAccount,
    ) -> Result<AccountNumber, VaultError>;

    /// Re-seal under the active suite and key, for rotation.
    ///
    /// # Errors
    /// [`VaultError`] when opening or sealing fails.
    fn reseal_account(
        &self,
        org: Uuid,
        employee: Uuid,
        sealed: &SealedAccount,
    ) -> Result<SealedAccount, VaultError>;
}

/// The holder name as the bank records it, trimmed.
///
/// # Errors
/// `account_holder_invalid` when empty or longer than 100 characters.
pub fn holder_name(text: &str) -> Result<String, KernelError> {
    let name = text.trim();
    if name.is_empty() || name.chars().count() > MAX_HOLDER_CHARS {
        return Err(
            KernelError::validation("the account holder name is required")
                .with_code("account_holder_invalid")
                .with_field("holder_name"),
        );
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code<T>(result: Result<T, KernelError>) -> Option<String> {
        result.err().and_then(|e| e.code).map(str::to_owned)
    }

    #[test]
    fn a_written_number_keeps_its_digits_and_shows_only_the_last_four() {
        let n = AccountNumber::parse("110-123-４５６７８９").unwrap();
        assert_eq!(n.digits(), "110123456789");
        assert_eq!(n.last4(), "6789");
        assert_eq!(format!("{n:?}"), "AccountNumber([redacted])");
        assert_eq!(AccountNumber::from_opened(n.digits()).unwrap(), n);
    }

    #[test]
    fn letters_and_odd_lengths_are_refused_without_echoing_the_input() {
        for bad in [
            "1234567",
            "12345678901234567",
            "1101234567ab",
            "1.10123456789E+11",
            "",
        ] {
            let error = AccountNumber::parse(bad).unwrap_err();
            assert_eq!(error.code, Some("account_number_invalid"), "{bad}");
            assert!(bad.is_empty() || !error.message.contains(bad));
        }
        assert_eq!(code(bank_code("88")).as_deref(), Some("bank_code_invalid"));
        assert_eq!(bank_code(" 088 ").unwrap(), "088");
    }

    #[test]
    fn a_holder_name_is_trimmed_and_required() {
        assert_eq!(holder_name("  Kim Minji ").unwrap(), "Kim Minji");
        assert_eq!(
            code(holder_name("   ")).as_deref(),
            Some("account_holder_invalid")
        );
    }
}
