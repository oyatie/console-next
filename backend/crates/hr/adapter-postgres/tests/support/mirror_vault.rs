// SPDX-License-Identifier: LicenseRef-Proprietary
//! The import tests' vault, shared by every harness that stages registration numbers.
use console_hr_domain::import::rrn_value::{Rrn, RrnVault, SealedRrn, VaultError};
use uuid::Uuid;

/// Test-only vault: the "ciphertext" is the digits reversed. Not cryptography;
/// the shell's vault (app `hr::rrn_vault`) is the real one.
pub struct MirrorVault;

impl RrnVault for MirrorVault {
    fn seal(&self, org: Uuid, rrn: &Rrn) -> Result<SealedRrn, VaultError> {
        Ok(SealedRrn {
            hmac: self.blind_index_v1(rrn),
            hmac_key_version: 1,
            hmac_v2: Some(self.blind_index(org, rrn)),
            blind_index_version: Some(2),
            ciphertext: rrn.digits().bytes().rev().chain([b'#'; 8]).collect(),
            nonce: vec![0; 24],
            dek_wrapped: vec![0; 16],
            dek_nonce: vec![0; 24],
            key_version: 1,
            masked: rrn.masked(),
            alg_id: None,
            kek_id: None,
            msg_id: None,
            commitment_tag: None,
        })
    }

    fn blind_index(&self, org: Uuid, rrn: &Rrn) -> Vec<u8> {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(org.as_bytes());
        hasher.update(rrn.digits().as_bytes());
        hasher.finalize().to_vec()
    }

    fn blind_index_v1(&self, rrn: &Rrn) -> Vec<u8> {
        rrn.digits().bytes().cycle().take(32).collect()
    }

    fn open(&self, _org: Uuid, sealed: &SealedRrn) -> Result<Rrn, VaultError> {
        let digits: Vec<u8> = sealed.ciphertext.iter().take(13).rev().copied().collect();
        Rrn::parse(std::str::from_utf8(&digits).map_err(|_| VaultError)?).map_err(|_| VaultError)
    }
}
