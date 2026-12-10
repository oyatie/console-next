#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_kernel_core::OrgId;
use console_platform_auth::{
    REFRESH_REUSE_GRACE, RefreshSuccessorKey, RefreshTokenStore, RefreshTokenUseError,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use time::{Duration, OffsetDateTime};

/// A pool that runs as the low-privilege `console_rt` role, so FORCE RLS on
/// `audit_events` actually applies (an owner/BYPASSRLS pool would mask a
/// missing-org-stamp break).
async fn runtime_role_pool(owner_pool: &PgPool) -> PgPool {
    let options = owner_pool.connect_options().as_ref().clone();
    PgPoolOptions::new()
        .max_connections(4)
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt").execute(conn).await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .unwrap()
}

/// Regression for the task #26 deferred site: `insert_audit_in_tx` inserted the
/// refresh/logout audit rows WITHOUT the `org_id` column (NULL). The FORCE-RLS
/// `audit_events` WITH CHECK permits NULL, so the write succeeded — but a
/// tenant-scoped `/api/audit` read (`USING (org_id = app.current_org)`) could
/// then never see these events.
///
/// RED (before the fix): the `auth.refresh` row lands with NULL org, so the
/// SAE-armed read below returns 0. GREEN: the row carries SAE and is visible.
#[sqlx::test(migrator = "MIGRATOR")]
async fn rotate_audit_row_is_visible_to_tenant_scoped_read_as_runtime_role(pool: PgPool) {
    let user_id = seed_user(&pool).await;
    let rt = runtime_role_pool(&pool).await;
    let store = RefreshTokenStore;
    let now = OffsetDateTime::now_utc();
    let ttl = Duration::days(30);
    let absolute_ttl = Duration::days(30);

    // Run the whole flow as `console_rt`; `issue_family`/`rotate` arm the org GUC
    // themselves, so they pass RLS just like production.
    let first = store
        .issue_family(&rt, user_id, OrgId::one(), now, ttl)
        .await
        .unwrap();
    store
        .rotate(
            &rt,
            &successor_key(),
            first.token.as_str(),
            now + Duration::minutes(1),
            ttl,
            absolute_ttl,
        )
        .await
        .unwrap();

    // As `console_rt`, armed to SAE: the rotate ('auth.refresh') row must be visible.
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(OrgId::one().as_uuid().to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE action = 'auth.refresh'")
            .fetch_one(tx.as_mut())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        count, 1,
        "rotate audit row must carry the tenant org so a tenant-scoped read sees it"
    );
}

async fn seed_user(pool: &PgPool) -> uuid::Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind("Refresh User")
    .bind(Vec::<String>::from(["MECHANIC".to_owned()]))
    .bind(*OrgId::one().as_uuid())
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn refresh_token_reuse_revokes_the_whole_family(pool: PgPool) {
    let user_id = seed_user(&pool).await;
    let store = RefreshTokenStore;
    let now = OffsetDateTime::now_utc();
    let ttl = Duration::days(30);
    // Wide absolute cap so this reuse test is unaffected by the family TTL ceiling.
    let absolute_ttl = Duration::days(30);

    let first = store
        .issue_family(&pool, user_id, OrgId::one(), now, ttl)
        .await
        .unwrap();
    let second = store
        .rotate(
            &pool,
            &successor_key(),
            first.token.as_str(),
            now + Duration::minutes(1),
            ttl,
            absolute_ttl,
        )
        .await
        .unwrap();
    age_spends(&pool, first.family_id).await;

    let reuse = store
        .rotate(
            &pool,
            &successor_key(),
            first.token.as_str(),
            now + Duration::minutes(2),
            ttl,
            absolute_ttl,
        )
        .await
        .unwrap_err();
    assert_eq!(reuse, RefreshTokenUseError::ReuseDetected);

    let after_reuse = store
        .rotate(
            &pool,
            &successor_key(),
            second.token.as_str(),
            now + Duration::minutes(3),
            ttl,
            absolute_ttl,
        )
        .await
        .unwrap_err();
    assert_eq!(after_reuse, RefreshTokenUseError::FamilyRevoked);

    let family = sqlx::query(
        "SELECT revoked_at, revoked_reason FROM auth_refresh_token_families WHERE id = $1",
    )
    .bind(first.family_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let revoked_at: Option<OffsetDateTime> = family.try_get("revoked_at").unwrap();
    let revoked_reason: Option<String> = family.try_get("revoked_reason").unwrap();
    assert!(revoked_at.is_some());
    assert_eq!(revoked_reason.as_deref(), Some("reuse_detected"));

    let token_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auth_refresh_tokens WHERE family_id = $1")
            .bind(first.family_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(token_rows, 2);

    let revoked_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM auth_refresh_tokens WHERE family_id = $1 AND revoked_at IS NOT NULL",
    )
    .bind(first.family_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(revoked_rows, 2);
}

/// A rotation past the family's absolute TTL (measured from creation) is rejected
/// and revokes the family, even when the presented token is otherwise valid,
/// unused, and not individually expired. This is the NIST AAL2 absolute
/// session-lifetime cap.
#[sqlx::test(migrator = "MIGRATOR")]
async fn rotation_past_family_absolute_ttl_revokes_the_family(pool: PgPool) {
    let user_id = seed_user(&pool).await;
    let store = RefreshTokenStore;
    let now = OffsetDateTime::now_utc();
    // Per-token TTL is generous so the rejection can ONLY come from the absolute
    // family cap, not from individual-token expiry.
    let ttl = Duration::days(30);
    let absolute_ttl = Duration::hours(24);

    let first = store
        .issue_family(&pool, user_id, OrgId::one(), now, ttl)
        .await
        .unwrap();

    // A rotation comfortably within the cap (and inside the INF-03 idle
    // window, which refresh also enforces) still succeeds.
    let second = store
        .rotate(
            &pool,
            &successor_key(),
            first.token.as_str(),
            now + Duration::minutes(10),
            ttl,
            absolute_ttl,
        )
        .await
        .unwrap();

    // One second past the absolute ceiling: rejected as FamilyRevoked. Anchored on
    // the stored creation instant, not `now`: issue takes max(host, DB clock), and a
    // Docker VM clock running ~2 s ahead (measured on Colima) put `now + 1 s` inside the cap.
    let expired = store
        .rotate(
            &pool,
            &successor_key(),
            second.token.as_str(),
            first.family_created_at + absolute_ttl + Duration::seconds(1),
            ttl,
            absolute_ttl,
        )
        .await
        .unwrap_err();
    assert_eq!(expired, RefreshTokenUseError::FamilyRevoked);

    // The family is revoked with the absolute-TTL reason.
    let family = sqlx::query(
        "SELECT revoked_at, revoked_reason FROM auth_refresh_token_families WHERE id = $1",
    )
    .bind(first.family_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let revoked_at: Option<OffsetDateTime> = family.try_get("revoked_at").unwrap();
    let revoked_reason: Option<String> = family.try_get("revoked_reason").unwrap();
    assert!(revoked_at.is_some());
    assert_eq!(revoked_reason.as_deref(), Some("absolute_ttl_exceeded"));

    // Every token in the family is now revoked, so no sibling can rotate either.
    let live_tokens: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM auth_refresh_tokens WHERE family_id = $1 AND revoked_at IS NULL",
    )
    .bind(first.family_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(live_tokens, 0);
}

/// Move a family's spends back past the reuse grace, which runs on the database clock.
async fn age_spends(pool: &PgPool, family: uuid::Uuid) {
    let past = (REFRESH_REUSE_GRACE + Duration::seconds(1)).as_seconds_f64();
    sqlx::query(
        "UPDATE auth_refresh_tokens SET used_at = used_at - make_interval(secs => $2) \
          WHERE family_id = $1 AND used_at IS NOT NULL",
    )
    .bind(family)
    .bind(past)
    .execute(pool)
    .await
    .unwrap();
}

/// The server-held key successors are derived under, fixed for these tests.
fn successor_key() -> RefreshSuccessorKey {
    RefreshSuccessorKey::derive(&[7; 32])
}

#[path = "refresh_tokens/grace.rs"]
mod grace;
#[path = "refresh_tokens/v2_security.rs"]
mod v2_security;

/// One migrator for every `#[sqlx::test]` in this file (expanded once, not per test).
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../db/migrations");
