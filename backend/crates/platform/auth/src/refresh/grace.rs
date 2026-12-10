// SPDX-License-Identifier: LicenseRef-Proprietary
//! The reuse grace: a reload can cancel a refresh response after its rotation
//! committed, so the browser presents the token that rotation spent again.
//! Inside the grace that token gets the same successor back; nothing new is
//! minted. Any other reuse revokes the whole family.

use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::hmac;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use console_kernel_core::OrgId;
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::token::{encode_refresh_token, hash_token_v2};
use super::{RefreshRotation, RefreshToken, RefreshTokenUseError};
use crate::AuthError;
use crate::refresh_audit::insert_refusal_audit_in_tx;

/// How long the token a rotation spent still answers with that rotation's own
/// successor. Any later replay, or a replay once the successor is used, is reuse.
pub const REFRESH_REUSE_GRACE: Duration = Duration::seconds(10);

// HKDF info, then its one-block counter: the key is apart from every other use of its master.
const SUCCESSOR_KEY_INFO: &[u8] = b"console.refresh_token.successor.v1\x01";
// Apart from both stored hash domains, so no stored hash is a derivation input.
const SUCCESSOR_DOMAIN: &[u8] = b"console.refresh_token.successor.v1\0";
const SEED_BYTES: usize = 32;

/// The server-held key every successor is derived under. It never reaches the
/// database, so a database reader who holds an earlier token of a family still
/// cannot compute the live one. When its master secret changes, a replay within
/// the grace of a refresh made under the old key no longer re-derives and counts
/// as reuse: acceptable, as only the grace around the key change is exposed.
pub struct RefreshSuccessorKey(hmac::Key);

impl RefreshSuccessorKey {
    /// The message its master is keyed over; every other use of that master must not share a prefix with it.
    pub const MASTER_MESSAGE: &'static [u8] = SUCCESSOR_KEY_INFO;

    /// HKDF-Expand (RFC 5869) of a uniformly random server master secret, which
    /// needs no extract step: one block, HMAC(master, info || 0x01).
    #[must_use]
    pub fn derive(master: &[u8; 32]) -> Self {
        let master = hmac::Key::new(hmac::HMAC_SHA256, master);
        let okm = tag(&master, &[SUCCESSOR_KEY_INFO]);
        Self(hmac::Key::new(hmac::HMAC_SHA256, &*okm))
    }
}

/// A successor that a committed rotation issued and that is still live.
pub(super) struct Successor {
    pub(super) token: RefreshToken,
    pub(super) id: Uuid,
    pub(super) expires_at: OffsetDateTime,
}

fn tag(key: &hmac::Key, parts: &[&[u8]]) -> Zeroizing<[u8; 32]> {
    let mut ctx = hmac::Context::with_key(key);
    for part in parts {
        ctx.update(part);
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(ctx.sign().as_ref());
    out
}

/// The stored seed derives nothing alone: the key and the spent token are never stored.
fn successor(key: &RefreshSuccessorKey, spent: &str, seed: &[u8]) -> RefreshToken {
    encode_refresh_token(&*tag(&key.0, &[SUCCESSOR_DOMAIN, seed, spent.as_bytes()]))
}

pub(super) fn new_successor(
    key: &RefreshSuccessorKey,
    spent: &str,
) -> Result<(RefreshToken, Zeroizing<[u8; SEED_BYTES]>), AuthError> {
    let mut seed = Zeroizing::new([0u8; SEED_BYTES]);
    SystemRandom::new()
        .fill(&mut *seed)
        .map_err(|_| AuthError::Csprng)?;
    Ok((successor(key, spent, &*seed), seed))
}

// Both instants are the database clock, so no host's skew moves the window;
// either side, should that clock step back.
fn within_grace(used_at: OffsetDateTime, now: OffsetDateTime) -> bool {
    (now - used_at).abs() <= REFRESH_REUSE_GRACE
}

/// Mark the token spent and keep only its seed, so an older token derives nothing.
/// The spend is stamped with the database clock, the one the grace runs on.
pub(super) async fn spend(
    tx: &mut Transaction<'_, Postgres>,
    family_id: Uuid,
    spent_id: Uuid,
    successor_id: Uuid,
    seed: &[u8; SEED_BYTES],
) -> Result<(), AuthError> {
    sqlx::query(
        "UPDATE auth_refresh_tokens SET successor_seed = NULL \
          WHERE family_id = $1 AND successor_seed IS NOT NULL",
    )
    .bind(family_id)
    .execute(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE auth_refresh_tokens \
            SET used_at = clock_timestamp(), replaced_by = $1, successor_seed = $2 \
          WHERE id = $3",
    )
    .bind(successor_id)
    .bind(seed.as_slice())
    .bind(spent_id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The successor a token spent within the grace hands out again, or `None` (reuse).
/// The caller holds the Account lock and the family row, which every rotation
/// of the successor takes too.
pub(super) async fn replayable(
    tx: &mut Transaction<'_, Postgres>,
    key: &RefreshSuccessorKey,
    spent: &str,
    spent_id: Uuid,
    used_at: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Result<Option<Successor>, AuthError> {
    let db_now: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(tx.as_mut())
        .await?;
    if !used_at.is_some_and(|used_at| within_grace(used_at, db_now)) {
        return Ok(None);
    }
    let row: Option<(Vec<u8>, Uuid, Vec<u8>, OffsetDateTime)> = sqlx::query_as(
        "SELECT p.successor_seed, s.id, s.token_hash, s.expires_at \
           FROM auth_refresh_tokens p \
           JOIN auth_refresh_tokens s ON s.id = p.replaced_by AND s.family_id = p.family_id \
          WHERE p.id = $1 AND p.revoked_at IS NULL AND p.successor_seed IS NOT NULL \
            AND s.used_at IS NULL AND s.revoked_at IS NULL AND s.expires_at > $2",
    )
    .bind(spent_id)
    .bind(now)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some((seed, id, stored_hash, expires_at)) = row else {
        return Ok(None);
    };
    let token = successor(key, spent, &Zeroizing::new(seed));
    // A seed that does not re-derive the stored successor is reuse, never trusted.
    if verify_slices_are_equal(&hash_token_v2(token.as_str()), &stored_hash).is_err() {
        return Ok(None);
    }
    Ok(Some(Successor {
        token,
        id,
        expires_at,
    }))
}

/// Reuse outside the grace: revoke the whole family and audit the refusal.
pub(super) async fn revoke_for_reuse(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user_id: Uuid,
    family_id: Uuid,
    reused_token_id: Uuid,
    now: OffsetDateTime,
) -> Result<RefreshRotation, AuthError> {
    sqlx::query(
        "UPDATE auth_refresh_token_families SET revoked_at = $1, revoked_reason = 'reuse_detected' \
          WHERE id = $2 AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(family_id)
    .execute(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE auth_refresh_tokens SET revoked_at = COALESCE(revoked_at, $1), \
                reuse_detected_at = CASE WHEN id = $2 THEN $1 ELSE reuse_detected_at END \
          WHERE family_id = $3",
    )
    .bind(now)
    .bind(reused_token_id)
    .bind(family_id)
    .execute(tx.as_mut())
    .await?;
    let after = serde_json::json!({
        "family_id": family_id,
        "revoked_reason": "reuse_detected",
        "reused_token_id": reused_token_id,
    });
    insert_refusal_audit_in_tx(
        tx,
        org,
        user_id,
        family_id,
        "auth.refresh.reuse_detected",
        now,
        after,
    )
    .await?;
    Ok(RefreshRotation::Terminal(
        RefreshTokenUseError::ReuseDetected,
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use time::macros::datetime;

    const SPENT: OffsetDateTime = datetime!(2026-12-10 09:00 UTC);
    const EPSILON: Duration = Duration::milliseconds(1);

    #[test]
    fn the_grace_is_inclusive_and_bounded_on_both_sides() {
        assert!(within_grace(SPENT, SPENT));
        assert!(within_grace(SPENT, SPENT + REFRESH_REUSE_GRACE));
        assert!(!within_grace(SPENT, SPENT + REFRESH_REUSE_GRACE + EPSILON));
        assert!(within_grace(SPENT, SPENT - REFRESH_REUSE_GRACE));
        assert!(!within_grace(SPENT, SPENT - REFRESH_REUSE_GRACE - EPSILON));
    }

    fn key(master: u8) -> RefreshSuccessorKey {
        RefreshSuccessorKey::derive(&[master; 32])
    }

    #[test]
    fn only_the_spent_token_with_its_seed_derives_the_successor() {
        let (token, seed) = new_successor(&key(7), "console_rt_spent").unwrap();
        assert_eq!(token, successor(&key(7), "console_rt_spent", &*seed));
        assert_ne!(token, successor(&key(7), "console_rt_other", &*seed));
        assert_ne!(
            token,
            successor(&key(7), "console_rt_spent", &[0u8; SEED_BYTES])
        );
        let suffix = token.as_str().strip_prefix("console_rt_").unwrap();
        assert_eq!(suffix.len(), 43);
    }

    #[test]
    fn a_database_reader_with_the_spent_token_cannot_derive_the_successor() {
        let (token, seed) = new_successor(&key(7), "console_rt_spent").unwrap();
        // All a database reader holding the spent token can compute: no server key.
        let keyless = hmac::Key::new(hmac::HMAC_SHA256, &*seed);
        let spent = b"console_rt_spent".as_slice();
        assert_ne!(
            token,
            encode_refresh_token(&*tag(&keyless, &[SUCCESSOR_DOMAIN, spent]))
        );
        assert_ne!(token, successor(&key(8), "console_rt_spent", &*seed));
    }

    #[test]
    fn the_successor_key_is_hkdf_expand_of_its_master() {
        let info = [SUCCESSOR_KEY_INFO.strip_suffix(b"\x01").unwrap()];
        let prk = aws_lc_rs::hkdf::Prk::new_less_safe(aws_lc_rs::hkdf::HKDF_SHA256, &[7; 32]);
        let okm = prk.expand(&info, hmac::HMAC_SHA256).unwrap();
        let expected = hmac::sign(&hmac::Key::from(okm), b"message");
        assert_eq!(*tag(&key(7).0, &[b"message"]), expected.as_ref());
    }
}
