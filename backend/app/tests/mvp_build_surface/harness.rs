// SPDX-License-Identifier: LicenseRef-Proprietary
//! The HTTP harness of `mvp_build_surface`: a router built from configuration
//! pairs, an administrator holding a real session token, and an authenticated GET.

use axum::body::{Body, to_bytes};
use console_app::{AppConfig, AppRole, AppState, DatabaseDependency, build_router};
use console_kernel_core::OrgId;
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings};
use http::{Request, StatusCode, header};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;

use super::TestError;

const ISSUER: &str = "console-platform-auth";
const AUDIENCE: &str = "console-api";

pub fn router(
    pool: PgPool,
    public_pem: String,
    web_dist: Option<&std::path::Path>,
    approvals: bool,
) -> Result<axum::Router, TestError> {
    let mut pairs = vec![
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        (
            "CONSOLE_RELEASE_TOGGLES",
            if approvals { "approvals" } else { "" }.to_owned(),
        ),
        ("CONSOLE_JWT_ISSUER", ISSUER.to_owned()),
        ("CONSOLE_JWT_AUDIENCE", AUDIENCE.to_owned()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", public_pem),
    ];
    if let Some(dist) = web_dist {
        pairs.push(("CONSOLE_WEB_DIST", dist.display().to_string()));
    }
    let config = AppConfig::from_pairs(pairs)?;
    Ok(build_router(AppState::new(
        config,
        DatabaseDependency::Postgres(pool),
    )?))
}

pub async fn admin_token(
    pool: &PgPool,
    private_pem: &str,
    public_pem: &str,
) -> Result<String, TestError> {
    let branch = console_platform_test_support::seed_branch(pool, "MVP region", "MVP branch").await;
    let user = console_platform_test_support::seed_user(pool, "MVP admin", "ADMIN", branch).await;
    let issuer = JwtIssuer::from_es256_pem(
        JwtSettings {
            issuer: ISSUER.to_owned(),
            audience: AUDIENCE.to_owned(),
            access_token_ttl: Duration::minutes(15),
        },
        private_pem.as_bytes(),
        public_pem.as_bytes(),
    )?;
    Ok(console_platform_test_support::issue_session_token(
        pool,
        &issuer,
        AccessTokenInput {
            subject: user,
            org_id: OrgId::one(),
            roles: vec!["ADMIN".to_owned()],
            branches: vec![branch],
            platform: false,
            support: None,
            read_only: false,
            display_name: None,
            feature_grants: Vec::new(),
            authz_subject_version: 0,
            authz_policy_version: 0,
            session_generation: 0,
            issued_at: OffsetDateTime::now_utc(),
        },
        None,
        vec![],
    )
    .await)
}

pub async fn get(
    router: &axum::Router,
    uri: &str,
    token: &str,
) -> Result<(StatusCode, String), TestError> {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())?,
        )
        .await?;
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await?;
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}
