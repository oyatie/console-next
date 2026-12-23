// SPDX-License-Identifier: LicenseRef-Proprietary
//! Session signing and verification settings shared by both HTTP test pool configurations.
use console_app::{AppConfig, AppRole};
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{AccessTokenInput, JwtIssuer, JwtSettings};
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const ISSUER: &str = "console-platform-auth";
const AUDIENCE: &str = "console-api";

pub fn keys() -> (String, String) {
    let key = SigningKey::generate();
    (
        key.to_pkcs8_pem(LineEnding::LF).unwrap().to_string(),
        key.verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap(),
    )
}

pub async fn token(
    pool: &PgPool,
    keys: &(String, String),
    org: Uuid,
    user: UserId,
    roles: &[&str],
) -> String {
    let issuer = JwtIssuer::from_es256_pem(
        JwtSettings {
            issuer: ISSUER.to_owned(),
            audience: AUDIENCE.to_owned(),
            access_token_ttl: Duration::minutes(15),
        },
        keys.0.as_bytes(),
        keys.1.as_bytes(),
    )
    .unwrap();
    console_platform_test_support::issue_session_token(
        pool,
        &issuer,
        AccessTokenInput {
            subject: user,
            org_id: OrgId::from_uuid(org),
            roles: roles.iter().map(|r| (*r).to_owned()).collect(),
            branches: Vec::new(),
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
    .await
}

/// The integrity screen's triage write and the head appointments stay closed until released.
const RELEASED: &str = "integrity-findings,org-head-appointments";
const RP_ORIGIN: &str = "https://auth.example.com";

pub fn app_config(
    keys: &(String, String),
    extra: impl IntoIterator<Item = (&'static str, String)>,
) -> AppConfig {
    let mut settings = vec![
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        ("CONSOLE_JWT_ISSUER", ISSUER.to_owned()),
        ("CONSOLE_JWT_AUDIENCE", AUDIENCE.to_owned()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", keys.1.clone()),
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", keys.0.clone()),
        ("CONSOLE_RELEASE_TOGGLES", RELEASED.to_owned()),
        ("CONSOLE_WEBAUTHN_RP_ID", "example.com".to_owned()),
        ("CONSOLE_WEBAUTHN_RP_ORIGIN", RP_ORIGIN.to_owned()),
    ];
    settings.extend(extra);
    // A release build validates this at configuration time, even for the
    // signed test sessions that never issue an OTP.
    #[cfg(not(debug_assertions))]
    settings.push((
        "CONSOLE_OTP_HMAC_KEY",
        format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    ));
    AppConfig::from_pairs(settings).unwrap()
}
