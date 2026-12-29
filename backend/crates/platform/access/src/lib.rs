// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tenant roles, grants and effective access — the use cases and their store
//! (decision #26 pilot roles slice; access-model AX-6 subset). The REST face
//! is `console-platform-access-rest`.
//!
//! Every check is a Cedar decision over the caller's own grants
//! ([`console_platform_authz::access`]): access management view / edit over the
//! whole tenant or over a grant's scope, and the grantor ceiling (GR-7). The
//! ops account passes by the platform policy. Nothing here names a role.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod access_review;
mod actor;
pub mod caveats;
pub mod closing;
mod dto;
pub mod effective;
pub mod employee_logins;
mod error;
pub mod former_job;
mod grant_ops;
mod grant_types;
pub mod grants;
mod grants_store;
pub mod invites;
pub mod log_review;
pub mod notice;
pub mod ops_holders;
pub mod pending;
pub mod requests;
mod role_requests;
pub mod roles;
mod roles_store;

pub use dto::{GrantOut, LineIn, LineOut, RoleOut, ScopeIn, ScopeOut, StepUp};
pub use error::{AccessError, AccessResult, Refusal};

use console_platform_auth::PasskeyService;
use console_platform_authz::access::{Domain, Level};
use console_platform_provisioning::BootstrapCredentialStore;
use sqlx::PgPool;

/// What the use cases run on.
#[derive(Clone)]
pub struct AccessService {
    pool: PgPool,
    /// Verifies the passkey step-up that granting access needs. `None` refuses it.
    step_up: Option<PasskeyService>,
    /// Issues first-sign-in bootstrap OTPs inside atomic invite transactions.
    bootstrap: BootstrapCredentialStore,
    /// Domains no role line may take yet: the release before them fails to read
    /// a stored line in a domain it does not know.
    held: Vec<Domain>,
    /// Lines whose only door is an unreleased screen: the catalog does not list them as enforced.
    held_lines: Vec<(Domain, Level)>,
}

impl AccessService {
    /// Verifies the fresh passkey a choice about access needs.
    pub async fn require_step_up(
        &self,
        principal: &console_platform_authz::Principal,
        step_up: Option<StepUp>,
    ) -> AccessResult<()> {
        actor::verify_step_up(self, principal, step_up).await
    }

    #[must_use]
    pub fn new(pool: PgPool, step_up: Option<PasskeyService>) -> Self {
        #[cfg(debug_assertions)]
        let bootstrap = BootstrapCredentialStore::default();
        #[cfg(not(debug_assertions))]
        let bootstrap = BootstrapCredentialStore::unconfigured();
        Self {
            pool,
            step_up,
            bootstrap,
            held: Vec::new(),
            held_lines: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_held_domains(mut self, held: Vec<Domain>) -> Self {
        self.held = held;
        self
    }

    /// Domains the catalog offers as not grantable, and role writes refuse.
    #[must_use]
    pub fn held_domains(&self) -> &[Domain] {
        &self.held
    }

    #[must_use]
    pub fn with_held_lines(mut self, held: Vec<(Domain, Level)>) -> Self {
        self.held_lines = held;
        self
    }

    /// Whether the screens a role line opens are released.
    #[must_use]
    pub fn line_released(&self, domain: Domain, level: Level) -> bool {
        !self.held.contains(&domain) && !self.held_lines.contains(&(domain, level))
    }

    #[must_use]
    pub fn with_bootstrap_credentials(mut self, bootstrap: BootstrapCredentialStore) -> Self {
        self.bootstrap = bootstrap;
        self
    }

    #[must_use]
    pub const fn pool(&self) -> &PgPool {
        &self.pool
    }
}
