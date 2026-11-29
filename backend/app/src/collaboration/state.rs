// SPDX-License-Identifier: LicenseRef-Proprietary
use console_platform_auth::{JwtVerifier, PasskeyService};
use sqlx::PgPool;

#[derive(Clone)]
pub(crate) struct CollaborationState {
    pub(super) pool: PgPool,
    pub(super) jwt_verifier: Option<JwtVerifier>,
    pub(super) passkey_step_up: Option<PasskeyService>,
}

impl CollaborationState {
    #[must_use]
    pub fn new(pool: PgPool, jwt_verifier: Option<JwtVerifier>) -> Self {
        Self {
            pool,
            jwt_verifier,
            passkey_step_up: None,
        }
    }

    #[must_use]
    pub fn with_passkey_step_up(mut self, passkey_step_up: Option<PasskeyService>) -> Self {
        self.passkey_step_up = passkey_step_up;
        self
    }
}
