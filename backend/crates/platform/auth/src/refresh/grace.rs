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

use super::token::{encode_refresh_token, hash_token_v2};
use super::{RefreshRotation, RefreshToken, RefreshTokenUseError};
use crate::AuthError;
use crate::refresh_audit::insert_refusal_audit_in_tx;

/// How long the token a rotation spent still answers with that rotation's own
/// successor. Any later replay, or a replay once the successor is used, is reuse.
pub const REFRESH_REUSE_GRACE: Duration = Duration::seconds(10);

// Apart from both stored hash domains, so no stored hash is a derivation input.
const SUCCESSOR_DOMAIN: &[u8] = b"console.refresh_token.successor.v1\0";
const SEED_BYTES: usize = 32;

/// A successor that a committed rotation issued and that is still live.
pub(super) struct Successor {
    pub(super) token: RefreshToken,
    pub(super) id: Uuid,
    pub(super) expires_at: OffsetDateTime,
}

/// The stored seed alone derives nothing: the spent token is never stored.
fn successor(spent: &str, seed: &[u8]) -> RefreshToken {
    let mut ctx = hmac::Context::with_key(&hmac::Key::new(hmac::HMAC_SHA256, seed));
    ctx.update(SUCCESSOR_DOMAIN);
    ctx.update(spent.as_bytes());
    encode_refresh_token(ctx.sign().as_ref())
}

pub(super) fn new_successor(spent: &str) -> Result<(RefreshToken, [u8; SEED_BYTES]), AuthError> {
    let mut seed = [0u8; SEED_BYTES];
    SystemRandom::new()
        .fill(&mut seed)
        .map_err(|_| AuthError::Csprng)?;
    Ok((successor(spent, &seed), seed))
}

// Either side: app hosts stamp the spend with their own clock, which may lead.
fn within_grace(used_at: OffsetDateTime, now: OffsetDateTime) -> bool {
    (now - used_at).abs() <= REFRESH_REUSE_GRACE
}

/// Mark the token spent and keep only its seed, so an older token derives nothing.
pub(super) async fn spend(
    tx: &mut Transaction<'_, Postgres>,
    family_id: Uuid,
    spent_id: Uuid,
    successor_id: Uuid,
    seed: &[u8],
    now: OffsetDateTime,
) -> Result<(), AuthError> {
    sqlx::query(
        "UPDATE auth_refresh_tokens SET successor_seed = NULL \
          WHERE family_id = $1 AND successor_seed IS NOT NULL",
    )
    .bind(family_id)
    .execute(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE auth_refresh_tokens SET used_at = $1, replaced_by = $2, successor_seed = $3 \
          WHERE id = $4",
    )
    .bind(now)
    .bind(successor_id)
    .bind(seed)
    .bind(spent_id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The successor a token spent within the grace hands out again, or `None` (reuse).
/// The caller holds the family row lock, which every rotation of the successor takes.
pub(super) async fn replayable(
    tx: &mut Transaction<'_, Postgres>,
    spent: &str,
    spent_id: Uuid,
    used_at: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Result<Option<Successor>, AuthError> {
    if !used_at.is_some_and(|used_at| within_grace(used_at, now)) {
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
    let token = successor(spent, &seed);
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

    #[test]
    fn only_the_spent_token_with_its_seed_derives_the_successor() {
        let (token, seed) = new_successor("console_rt_spent").unwrap();
        assert_eq!(token, successor("console_rt_spent", &seed));
        assert_ne!(token, successor("console_rt_other", &seed));
        assert_ne!(token, successor("console_rt_spent", &[0u8; SEED_BYTES]));
        let suffix = token.as_str().strip_prefix("console_rt_").unwrap();
        assert_eq!(suffix.len(), 43);
    }
}
