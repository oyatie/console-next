// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_app::{AppConfig, AppRole, AppState, DatabaseDependency};

pub(super) struct Keys {
    pub(super) private_pem: String,
    pub(super) public_pem: String,
}

pub(super) fn gen_keys() -> Keys {
    let signing_key = SigningKey::generate();
    Keys {
        private_pem: signing_key
            .to_pkcs8_pem(LineEnding::LF)
            .unwrap()
            .to_string(),
        public_pem: signing_key
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap(),
    }
}

pub(super) fn app_state(pool: PgPool, keys: &Keys) -> AppState {
    let config = AppConfig::from_pairs([
        ("CONSOLE_APP_ROLE", AppRole::Api.to_string()),
        ("CONSOLE_HTTP_ADDR", "127.0.0.1:0".to_owned()),
        ("CONSOLE_JWT_ISSUER", TEST_ISSUER.to_owned()),
        ("CONSOLE_JWT_AUDIENCE", TEST_AUDIENCE.to_owned()),
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", keys.private_pem.clone()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", keys.public_pem.clone()),
        ("CONSOLE_WEBAUTHN_RP_ID", TEST_RP_ID.to_owned()),
        ("CONSOLE_WEBAUTHN_RP_ORIGIN", TEST_ORIGIN.to_owned()),
        ("CONSOLE_WEBAUTHN_RP_NAME", "Console".to_owned()),
        (
            "CONSOLE_RELEASE_TOGGLES",
            "notification-center,setup-step-owners,hr-custom-fields".to_owned(),
        ),
    ])
    .unwrap();
    AppState::new(config, DatabaseDependency::Postgres(pool)).unwrap()
}
