// SPDX-License-Identifier: LicenseRef-Proprietary
use std::sync::Arc;

use console_entity_adapter_juso::JusoClient;
use console_entity_adapter_postgres::{
    GovernedCorrectionPort, OrgUnitSetupWritePort, PgEntityStore,
};
use console_platform_auth::JwtVerifier;

#[derive(Clone)]
pub struct EntityRestState {
    pub(crate) store: PgEntityStore,
    pub(crate) jwt_verifier: Option<JwtVerifier>,
    /// The canonical OrgUnit seam (composition root). `None` refuses setup
    /// org-unit writes with 503 rather than writing outside the owner.
    pub(crate) org_units: Option<Arc<dyn OrgUnitSetupWritePort>>,
    /// The juso proxies. `None` answers `UNAVAILABLE` (manual entry).
    pub(crate) juso: Option<Arc<JusoClient>>,
    pub(crate) checks:
        Option<Arc<dyn console_entity_application::registration_check::RegistrationCheck>>,
    /// Consumer for post-go-live identifier corrections; `None` fails closed.
    pub(crate) governed: Option<Arc<dyn GovernedCorrectionPort>>,
}

impl EntityRestState {
    #[must_use]
    pub fn new(
        store: PgEntityStore,
        jwt_verifier: Option<JwtVerifier>,
        org_units: Option<Arc<dyn OrgUnitSetupWritePort>>,
    ) -> Self {
        Self {
            store,
            jwt_verifier,
            org_units,
            juso: None,
            checks: None,
            governed: None,
        }
    }

    #[must_use]
    pub fn with_registration_check(
        mut self,
        port: Arc<dyn console_entity_application::registration_check::RegistrationCheck>,
    ) -> Self {
        self.checks = Some(port);
        self
    }

    /// Serve road-name address / detailed address search through `juso` (keys
    /// from the server environment, `JusoConfig::from_env`).
    #[must_use]
    pub fn with_juso(mut self, juso: Arc<JusoClient>) -> Self {
        self.juso = Some(juso);
        self
    }

    /// Admit post-go-live identifier corrections through governed exceptions.
    #[must_use]
    pub fn with_governed_corrections(mut self, port: Arc<dyn GovernedCorrectionPort>) -> Self {
        self.governed = Some(port);
        self
    }
}
