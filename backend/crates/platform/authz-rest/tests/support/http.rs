// SPDX-License-Identifier: LicenseRef-Proprietary
//! The authenticated router over `console_rt`, and a signed session for one account.
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings, JwtVerifier};
use console_platform_authz_rest::{CedarPolicyRestState, PgCedarPolicyStore, router};
use console_platform_test_support::{issue_session_token, runtime_role_pool};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub async fn policy_router(pool: &PgPool) -> (axum::Router, JwtIssuer) {
    let key = SigningKey::generate();
    let settings = JwtSettings {
        issuer: "policy-api-test".to_owned(),
        audience: "policy-api-test".to_owned(),
        access_token_ttl: Duration::minutes(15),
    };
    let public = key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let issuer = JwtIssuer::from_es256_pem(
        settings.clone(),
        key.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes(),
        public.as_bytes(),
    )
    .unwrap();
    let verifier = JwtVerifier::from_es256_public_pem(settings, public.as_bytes()).unwrap();
    let store = PgCedarPolicyStore::new(runtime_role_pool(pool).await);
    (
        router(CedarPolicyRestState::new(store, Some(verifier))),
        issuer,
    )
}

pub async fn administrator_token(
    pool: &PgPool,
    issuer: &JwtIssuer,
    org: Uuid,
    user: UserId,
) -> String {
    issue_session_token(
        pool,
        issuer,
        AccessTokenInput {
            subject: user,
            org_id: OrgId::from_uuid(org),
            roles: vec!["SUPER_ADMIN".to_owned()],
            branches: vec![],
            platform: false,
            support: None,
            read_only: false,
            display_name: None,
            feature_grants: vec![],
            authz_subject_version: 0,
            authz_policy_version: 0,
            session_generation: 0,
            issued_at: OffsetDateTime::now_utc(),
        },
        None,
        vec![],
    )
    .await
}
