//! `HrService`: the facade the HR REST handlers call (backend-module-map
//! §1.3). Its methods live beside their subdomain, one `impl` per file.

use std::fmt;
use std::sync::Arc;

use crate::bank_account::BankSoleHolderPort;
use crate::directory::data_health::NextPaydayPort;
use console_entity_adapter_postgres::OrgUnitSetupWritePort;
use console_hr_domain::import::rrn_value::RrnVault;
use sqlx::PgPool;

#[derive(Clone)]
pub struct HrService {
    pub(crate) pool: PgPool,
    pub(crate) rrn_vault: Option<Arc<dyn RrnVault>>,
    /// The org-tree writer an import uses to create the departments its file names during setup.
    pub(crate) org_units: Option<Arc<dyn OrgUnitSetupWritePort>>,
    /// The governed exception a salary account's only Bank holder confirms it alone on.
    pub(crate) bank_sole_holder: Option<Arc<dyn BankSoleHolderPort>>,
    /// Payroll's calendar; without it no missing detail is dated by a payday.
    pub(crate) next_paydays: Option<Arc<dyn NextPaydayPort>>,
}

impl fmt::Debug for HrService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HrService")
            .field("has_rrn_vault", &self.rrn_vault.is_some())
            .field("has_org_units", &self.org_units.is_some())
            .field("has_bank_sole_holder", &self.bank_sole_holder.is_some())
            .field("has_next_paydays", &self.next_paydays.is_some())
            .finish_non_exhaustive()
    }
}

impl HrService {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            rrn_vault: None,
            org_units: None,
            bank_sole_holder: None,
            next_paydays: None,
        }
    }

    #[must_use]
    pub fn with_rrn_vault(mut self, rrn_vault: Option<Arc<dyn RrnVault>>) -> Self {
        self.rrn_vault = rrn_vault;
        self
    }

    #[must_use]
    pub fn with_org_units(mut self, org_units: Arc<dyn OrgUnitSetupWritePort>) -> Self {
        self.org_units = Some(org_units);
        self
    }

    #[must_use]
    pub fn with_bank_sole_holder(mut self, port: Arc<dyn BankSoleHolderPort>) -> Self {
        self.bank_sole_holder = Some(port);
        self
    }

    #[must_use]
    pub fn with_next_paydays(mut self, port: Arc<dyn NextPaydayPort>) -> Self {
        self.next_paydays = Some(port);
        self
    }
}
