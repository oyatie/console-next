//! Resident registration number value kept by employee import and identity workflows:
//! checked for shape and a real birth date, sealed and matched only through the [`RrnVault`] port
//! (keys live with the shell, never in the database). `Debug` is redacted.
//!
//! Citizen RRNs (7th digit `1..=4`) validate shape and birth date only because post-October 2020
//! citizen issuances omit a check digit. Alien registration numbers (`ARC`) and domestic residence
//! numbers (`DOMESTIC_RESIDENCE`, 7th digit `5..=8`) enforce the Ministry of Justice Mod-11 check
//! digit via [`Rrn::passes_mod11`]. When the sex field is omitted on import, sex is derived from
//! the 7th digit per product policy.

use time::{Date, Month};
use uuid::Uuid;

use super::pii::is_stripped_zero_rrn;

/// A 13-digit resident registration number that passed [`Rrn::parse`].
#[derive(Clone, PartialEq, Eq)]
pub struct Rrn(String);

impl std::fmt::Debug for Rrn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rrn([redacted])")
    }
}

/// Why a cell is not a resident registration number the import can keep (code `rrn_invalid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RrnInvalid;

/// A number cell as the importer reads it: whitespace dropped, full-width
/// characters and Unicode dashes as their ASCII forms. Sealing, the value-shape
/// suggestion and the web sheet read a registration number through this alone.
#[must_use]
pub fn number_text(text: &str) -> String {
    super::cells::half_width(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{fe58}' | '\u{fe63}' => '-',
            c => c,
        })
        .collect()
}

/// The birth date in a number's first seven digits, which [`Rrn::masked`] keeps too: the seventh says the century, in a
/// foreigner's number as well. None for a day that does not exist.
#[must_use]
pub fn birth_date_of(number: &str) -> Option<Date> {
    let digits: Vec<u8> = number.bytes().filter(|b| *b != b'-').take(7).collect();
    let [y1, y2, m1, m2, d1, d2, seventh] = digits[..] else {
        return None;
    };
    let two = |tens: u8, ones: u8| {
        (tens.is_ascii_digit() && ones.is_ascii_digit()).then(|| (tens - b'0') * 10 + ones - b'0')
    };
    let century = match seventh {
        b'1' | b'2' | b'5' | b'6' => 1900,
        b'3' | b'4' | b'7' | b'8' => 2000,
        _ => return None,
    };
    let month = Month::try_from(two(m1, m2)?).ok()?;
    Date::from_calendar_date(century + i32::from(two(y1, y2)?), month, two(d1, d2)?).ok()
}

impl Rrn {
    /// `900101-1234567`, `9001011234567`, or a whole number Excel stripped
    /// the leading zero from (a 2000s birth year).
    ///
    /// # Errors
    /// [`RrnInvalid`] for anything else, including an impossible birth date.
    pub fn parse(text: &str) -> Result<Self, RrnInvalid> {
        let read = number_text(text);
        let whole = read.strip_suffix(".0").unwrap_or(&read);
        let digits: String = if is_stripped_zero_rrn(whole) {
            format!("{whole:0>13}")
        } else {
            let (head, tail) = match whole.split_once('-') {
                Some((head, tail)) => (head, tail),
                None if whole.len() == 13 => whole.split_at_checked(6).ok_or(RrnInvalid)?,
                None => return Err(RrnInvalid),
            };
            format!("{head}{tail}")
        };
        let b = digits.as_bytes();
        if b.len() != 13 || !b.iter().all(u8::is_ascii_digit) {
            return Err(RrnInvalid);
        }
        birth_date_of(&digits).ok_or(RrnInvalid)?;
        Ok(Self(digits))
    }

    /// The 13 digits (for the vault only).
    #[must_use]
    pub fn digits(&self) -> &str {
        &self.0
    }

    /// Storage compatibility only: required by the legacy column CHECKs. Never display this value.
    #[must_use]
    pub fn masked(&self) -> String {
        format!("{}-{}******", &self.0[..6], &self.0[6..7])
    }

    /// 7th digit (`1..=8`) classifying citizen vs foreign/domestic residence and binary sex.
    #[must_use]
    pub fn seventh_digit(&self) -> u8 {
        self.0.as_bytes()[6] - b'0'
    }

    /// Check the 13th Mod-11 check digit.
    ///
    /// Citizen numbers (`1..=4`) use `(11 - (sum % 11)) % 10`; alien registration and domestic
    /// residence numbers (`5..=8`) use the Ministry of Justice check formula
    /// `((11 - (sum % 11)) % 10 + 2) % 10`.
    #[must_use]
    pub fn passes_mod11(&self) -> bool {
        const WEIGHTS: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
        let b = self.0.as_bytes();
        let sum: u32 = WEIGHTS
            .iter()
            .enumerate()
            .map(|(i, w)| u32::from(b[i] - b'0') * w)
            .sum();
        let base = (11 - (sum % 11)) % 10;
        let expected = match self.seventh_digit() {
            5..=8 => (base + 2) % 10,
            _ => base,
        };
        u32::from(b[12] - b'0') == expected
    }
}

/// A sealed resident registration number as stored (employee_rrn,
/// data_import_row_identities).
#[derive(Clone, PartialEq, Eq)]
pub struct SealedRrn {
    /// Legacy v1 HMAC-SHA256 matching key (retained during N-1 rollout).
    pub hmac: Vec<u8>,
    pub hmac_key_version: i16,
    /// Tenant-bound HKDF-SHA256 + HMAC-SHA256 blind index (`version >= 2`).
    pub hmac_v2: Option<Vec<u8>>,
    pub blind_index_version: Option<i16>,
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub dek_wrapped: Vec<u8>,
    pub dek_nonce: Vec<u8>,
    pub key_version: i16,
    pub masked: String,
    pub alg_id: Option<String>,
    pub kek_id: Option<String>,
    pub msg_id: Option<Vec<u8>>,
    pub commitment_tag: Option<Vec<u8>>,
}

impl std::fmt::Debug for SealedRrn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SealedRrn")
            .field(
                "hmac",
                &format_args!("[redacted; {} bytes]", self.hmac.len()),
            )
            .field("hmac_key_version", &self.hmac_key_version)
            .field(
                "hmac_v2",
                &self
                    .hmac_v2
                    .as_ref()
                    .map(|h| format!("[redacted; {} bytes]", h.len())),
            )
            .field("blind_index_version", &self.blind_index_version)
            .field(
                "ciphertext",
                &format_args!("[redacted; {} bytes]", self.ciphertext.len()),
            )
            .field(
                "nonce",
                &format_args!("[redacted; {} bytes]", self.nonce.len()),
            )
            .field(
                "dek_wrapped",
                &format_args!("[redacted; {} bytes]", self.dek_wrapped.len()),
            )
            .field(
                "dek_nonce",
                &format_args!("[redacted; {} bytes]", self.dek_nonce.len()),
            )
            .field("key_version", &self.key_version)
            .field("masked", &"[redacted]")
            .field("alg_id", &self.alg_id)
            .field("kek_id", &self.kek_id)
            .field(
                "msg_id",
                &self
                    .msg_id
                    .as_ref()
                    .map(|m| format!("[redacted; {} bytes]", m.len())),
            )
            .field(
                "commitment_tag",
                &self
                    .commitment_tag
                    .as_ref()
                    .map(|t| format!("[redacted; {} bytes]", t.len())),
            )
            .finish()
    }
}

/// The vault failed (no key, wrong key, tampered row). Carries no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultError;

/// Seals, opens and blind-indexes a resident registration number. The shell
/// implements it with keys from its environment; a tenant's rows are bound to
/// the tenant.
pub trait RrnVault: Send + Sync {
    /// # Errors
    /// [`VaultError`] when sealing fails.
    fn seal(&self, org: Uuid, rrn: &Rrn) -> Result<SealedRrn, VaultError>;

    /// Tenant-bound v2+ blind index of `rrn` under the active key version.
    fn blind_index(&self, org: Uuid, rrn: &Rrn) -> Vec<u8>;

    /// Legacy v1 (un-tenanted) blind index for N-1 dual-write compatibility.
    fn blind_index_v1(&self, rrn: &Rrn) -> Vec<u8> {
        let _ = rrn;
        Vec::new()
    }

    /// Active tenant-bound blind-index version (`>= 2`).
    fn active_blind_index_version(&self) -> i16 {
        2
    }

    /// All tenant-bound v2+ blind-index candidates for `rrn` (active/newest first).
    fn blind_index_v2_candidates(&self, org: Uuid, rrn: &Rrn) -> Vec<Vec<u8>> {
        vec![self.blind_index(org, rrn)]
    }

    /// Derive tenant-bound v2+ candidates from an existing [`SealedRrn`],
    /// keeping plaintext inside the vault.
    ///
    /// # Errors
    /// [`VaultError`] when opening `sealed` fails.
    fn blind_index_v2_candidates_from_sealed(
        &self,
        org: Uuid,
        sealed: &SealedRrn,
    ) -> Result<Vec<Vec<u8>>, VaultError> {
        let rrn = self.open(org, sealed)?;
        let mut candidates = self.blind_index_v2_candidates(org, &rrn);
        if let Some(existing) = &sealed.hmac_v2
            && !candidates.iter().any(|c| c == existing)
        {
            candidates.push(existing.clone());
        }
        Ok(candidates)
    }

    /// Recompute `(rrn_hmac_v2, blind_index_version)` for batched backfill.
    ///
    /// # Errors
    /// [`VaultError`] when opening `sealed` fails.
    fn rekey_blind_index_v2(
        &self,
        org: Uuid,
        sealed: &SealedRrn,
    ) -> Result<(Vec<u8>, i16), VaultError> {
        let rrn = self.open(org, sealed)?;
        Ok((
            self.blind_index(org, &rrn),
            self.active_blind_index_version(),
        ))
    }

    /// Active envelope key version written by [`RrnVault::seal`] (`3` = AWS-ESDK-v2).
    fn active_envelope_key_version(&self) -> i16 {
        3
    }

    /// Canonical `alg_id` written by [`RrnVault::seal`], if crypto-agile (`v3+`).
    fn active_alg_id(&self) -> Option<&str> {
        None
    }

    /// Active wrapping KEK identifier written by [`RrnVault::seal`], if any.
    fn active_kek_id(&self) -> Option<&str> {
        None
    }

    /// Re-seal `sealed`'s AEAD envelope under the active writer suite and KEK,
    /// preserving `hmac`, `hmac_key_version`, `hmac_v2`, `blind_index_version`,
    /// and `masked` so N-1 blind-index compatibility stays intact.
    ///
    /// # Errors
    /// [`VaultError`] when opening or re-sealing `sealed` fails.
    fn reseal(&self, org: Uuid, sealed: &SealedRrn) -> Result<SealedRrn, VaultError> {
        let rrn = self.open(org, sealed)?;
        let fresh = self.seal(org, &rrn)?;
        Ok(SealedRrn {
            hmac: sealed.hmac.clone(),
            hmac_key_version: sealed.hmac_key_version,
            hmac_v2: sealed.hmac_v2.clone(),
            blind_index_version: sealed.blind_index_version,
            ciphertext: fresh.ciphertext,
            nonce: fresh.nonce,
            dek_wrapped: fresh.dek_wrapped,
            dek_nonce: fresh.dek_nonce,
            key_version: fresh.key_version,
            masked: sealed.masked.clone(),
            alg_id: fresh.alg_id,
            kek_id: fresh.kek_id,
            msg_id: fresh.msg_id,
            commitment_tag: fresh.commitment_tag,
        })
    }

    /// # Errors
    /// [`VaultError`] for a wrong key, another tenant's row or a tampered one.
    fn open(&self, org: Uuid, sealed: &SealedRrn) -> Result<Rrn, VaultError>;

    /// Resolve a tenant-scoped vault for `org` at an async boundary, or
    /// `Ok(None)` when the implementation has no per-tenant key store.
    fn scoped_for_org<'a>(&'a self, _org: Uuid) -> ScopedRrnVaultFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    /// Resolve the read-only target `kek_id` for `org` without provisioning or
    /// mutating per-tenant key rows.
    fn target_kek_for_org<'a>(&'a self, _org: Uuid) -> TargetRrnKekFuture<'a> {
        let kek = self.active_kek_id().map(str::to_owned);
        Box::pin(async move { Ok(kek) })
    }

    /// The salary bank account vault over the same keys, when this vault seals accounts too.
    fn accounts(&self) -> Option<&dyn crate::personal::bank_account::AccountVault> {
        None
    }
}

/// Boxed future returned by [`RrnVault::scoped_for_org`].
pub type ScopedRrnVaultFuture<'a> = std::pin::Pin<
    Box<
        dyn core::future::Future<Output = Result<Option<std::sync::Arc<dyn RrnVault>>, VaultError>>
            + Send
            + 'a,
    >,
>;

/// Boxed future returned by [`RrnVault::target_kek_for_org`].
pub type TargetRrnKekFuture<'a> = std::pin::Pin<
    Box<dyn core::future::Future<Output = Result<Option<String>, VaultError>> + Send + 'a>,
>;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// One reading for sealing, suggestion and the web sheet: every shared form reads as listed.
    #[test]
    fn every_shared_form_of_a_number_reads_as_listed() {
        let shared: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../packages/i18n/src/catalogs/import-value-spellings.json"
        ))
        .unwrap();
        let forms: Vec<(String, Option<String>)> =
            serde_json::from_value(shared["registration_number_forms"].clone()).unwrap();
        for (typed, digits) in forms {
            let read = Rrn::parse(&typed).ok().map(|rrn| rrn.digits().to_owned());
            assert_eq!(read, digits, "{typed:?}");
        }
    }

    #[test]
    fn spellings_of_one_number_parse_to_one_value() {
        let a = Rrn::parse("900101-1234567").unwrap();
        assert_eq!(Rrn::parse(" 9001011234567 ").unwrap(), a);
        assert_eq!(a.masked(), "900101-1******");
        assert!(!format!("{a:?}").chars().any(|c| c.is_ascii_digit()));
        // 2005-01-01, the leading zero stripped by Excel.
        let b = Rrn::parse("501013234567").unwrap();
        assert_eq!(b.digits(), "0501013234567");
        assert_eq!(Rrn::parse("501013234567.0").unwrap(), b);
        assert!(!format!("{a:?}").contains("234567"));
    }

    /// The mask a stored number keeps says the date as the number itself does.
    #[test]
    fn the_first_seven_digits_say_the_birth_date() {
        for (number, born) in [
            ("620304-1234567", Some("1962-03-04")),
            ("050101-4234567", Some("2005-01-01")),
            ("900101-5000014", Some("1990-01-01")),
            ("050101-8234567", Some("2005-01-01")),
            ("620304-1******", Some("1962-03-04")),
            ("000229-3******", Some("2000-02-29")),
            ("000229-1******", None),
            ("901301-1******", None),
            ("620304-9******", None),
            ("620304", None),
        ] {
            let read = birth_date_of(number).map(|day| day.to_string());
            assert_eq!(read.as_deref(), born, "{number}");
        }
    }

    #[test]
    fn mod11_validates_arc_and_domestic_residence_check_digits() {
        let valid = Rrn::parse("900101-5000014").unwrap();
        assert!(valid.passes_mod11());
        let invalid = Rrn::parse("900101-5000010").unwrap();
        assert!(!invalid.passes_mod11());
    }

    #[test]
    fn anything_else_is_invalid() {
        for bad in [
            "",
            "900101-123456",
            "900101-9234567",
            "901301-1234567",
            "900230-2234567",
            "90010112345678",
            "abcdef-1234567",
        ] {
            assert_eq!(Rrn::parse(bad), Err(RrnInvalid), "{bad}");
        }
    }

    #[test]
    fn property_every_valid_birth_date_and_gender_digit_round_trips() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..2_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let gender = b"12345678"[(seed % 8) as usize];
            let year = if matches!(gender, b'1' | b'2' | b'5' | b'6') {
                1900
            } else {
                2000
            } + (seed >> 8) % 100;
            let day = Date::from_calendar_date(year as i32, Month::January, 1).unwrap()
                + time::Duration::days(((seed >> 20) % 365) as i64);
            if day.year() != year as i32 {
                continue;
            }
            let text = format!(
                "{:02}{:02}{:02}-{}{:06}",
                year % 100,
                u8::from(day.month()),
                day.day(),
                gender as char,
                (seed >> 32) % 1_000_000
            );
            let rrn = Rrn::parse(&text).unwrap();
            assert_eq!(rrn.masked(), format!("{}******", &text[..8]));
            assert_eq!(Rrn::parse(rrn.digits()).unwrap(), rrn);
        }
    }
}
