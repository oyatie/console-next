// SPDX-License-Identifier: LicenseRef-Proprietary
//! A token replayed right after its rotation answers with that rotation's
//! successor; every other replay still revokes the whole family.

use super::{MIGRATOR, seed_user, successor_key};
use console_kernel_core::OrgId;
use console_platform_auth::{
    REFRESH_REUSE_GRACE, RefreshTokenIssue, RefreshTokenStore, RefreshTokenUseError,
};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const TTL: Duration = Duration::days(30);

async fn rotate(
    pool: &PgPool,
    token: &RefreshTokenIssue,
    now: OffsetDateTime,
) -> Result<RefreshTokenIssue, RefreshTokenUseError> {
    RefreshTokenStore
        .rotate(pool, &successor_key(), token.token.as_str(), now, TTL, TTL)
        .await
}

/// A family rotated once, and the stored spend time the window runs from.
async fn rotated_once(pool: &PgPool) -> (RefreshTokenIssue, RefreshTokenIssue, OffsetDateTime) {
    let user = seed_user(pool).await;
    let now = OffsetDateTime::now_utc();
    let first = RefreshTokenStore
        .issue_family(pool, user, OrgId::one(), now, TTL)
        .await
        .unwrap();
    let second = rotate(pool, &first, now).await.unwrap();
    // Read back: the spend time takes the database clock when it leads the host.
    let used_at = sqlx::query_scalar("SELECT used_at FROM auth_refresh_tokens WHERE id = $1")
        .bind(first.token_id)
        .fetch_one(pool)
        .await
        .unwrap();
    (first, second, used_at)
}

/// The family's revocation reason, its token rows and its replay audit actions.
async fn family(pool: &PgPool, family: Uuid) -> (Option<String>, i64, Vec<String>) {
    sqlx::query_as(
        "SELECT f.revoked_reason, \
                (SELECT count(*) FROM auth_refresh_tokens t WHERE t.family_id = f.id), \
                ARRAY(SELECT a.action FROM audit_events a \
                      WHERE a.target_id = f.id::text \
                        AND a.action IN ('auth.refresh.grace_replay', 'auth.refresh.reuse_detected') \
                      ORDER BY a.action) \
           FROM auth_refresh_token_families f WHERE f.id = $1",
    )
    .bind(family)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn replay_within_the_window_returns_the_same_successor(pool: PgPool) {
    let (first, second, used_at) = rotated_once(&pool).await;
    let replay = rotate(&pool, &first, used_at + Duration::seconds(1))
        .await
        .unwrap();
    assert_eq!(replay.token, second.token);
    assert_eq!(
        (replay.token_id, replay.family_id),
        (second.token_id, second.family_id)
    );
    // No second successor was minted and the family stays live.
    assert_eq!(
        family(&pool, first.family_id).await,
        (None, 2, vec!["auth.refresh.grace_replay".to_owned()])
    );
    rotate(&pool, &second, used_at + Duration::seconds(2))
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn replay_after_the_window_revokes_the_family(pool: PgPool) {
    let (first, second, used_at) = rotated_once(&pool).await;
    let late = used_at + REFRESH_REUSE_GRACE + Duration::seconds(1);
    assert_eq!(
        rotate(&pool, &first, late).await.unwrap_err(),
        RefreshTokenUseError::ReuseDetected
    );
    assert_eq!(
        family(&pool, first.family_id).await,
        (
            Some("reuse_detected".to_owned()),
            2,
            vec!["auth.refresh.reuse_detected".to_owned()]
        )
    );
    assert_eq!(
        rotate(&pool, &second, late).await.unwrap_err(),
        RefreshTokenUseError::FamilyRevoked
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_token_two_rotations_back_revokes_the_family(pool: PgPool) {
    let (first, second, used_at) = rotated_once(&pool).await;
    let third = rotate(&pool, &second, used_at + Duration::seconds(1))
        .await
        .unwrap();
    // Only the latest spent token keeps a seed, so no older token derives its successor.
    let seeds: (bool, Vec<Uuid>) = sqlx::query_as(
        "SELECT (SELECT successor_seed IS NULL FROM auth_refresh_tokens WHERE id = $1), \
                ARRAY(SELECT id FROM auth_refresh_tokens \
                      WHERE family_id = $2 AND successor_seed IS NOT NULL)",
    )
    .bind(first.token_id)
    .bind(first.family_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(seeds, (true, vec![second.token_id]));
    assert_eq!(
        rotate(&pool, &first, used_at + Duration::seconds(2))
            .await
            .unwrap_err(),
        RefreshTokenUseError::ReuseDetected
    );
    assert_eq!(
        family(&pool, first.family_id).await.0.as_deref(),
        Some("reuse_detected")
    );
    assert_eq!(
        rotate(&pool, &third, used_at + Duration::seconds(3))
            .await
            .unwrap_err(),
        RefreshTokenUseError::FamilyRevoked
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn concurrent_replays_in_the_window_share_one_successor(pool: PgPool) {
    let user = seed_user(&pool).await;
    let now = OffsetDateTime::now_utc();
    let first = RefreshTokenStore
        .issue_family(&pool, user, OrgId::one(), now, TTL)
        .await
        .unwrap();
    // Each future holds its own connection; the family lock orders them.
    let (a, b) = tokio::join!(rotate(&pool, &first, now), rotate(&pool, &first, now));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!((a.token.clone(), a.token_id), (b.token.clone(), b.token_id));
    let (revoked, tokens, _) = family(&pool, first.family_id).await;
    assert_eq!((revoked, tokens), (None, 2));
}
