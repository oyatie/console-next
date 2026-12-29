// SPDX-License-Identifier: LicenseRef-Proprietary
//! Import jobs whose driver died with its process: applies, undos and start-overs are driven to their end.

use std::sync::Arc;

use console_hr_adapter_postgres::HrService;
use console_hr_domain::import::rrn_value::RrnVault;

pub async fn tick(pool: sqlx::PgPool, vault: Option<Arc<dyn RrnVault>>) {
    let hr = HrService::new(pool).with_org_units(crate::entity_wiring::org_unit_port());
    // The claim is SKIP LOCKED, so replicas never drive one twice.
    match hr
        .clone()
        .with_rrn_vault(vault)
        .resume_stale_applies()
        .await
    {
        Ok(0) => {}
        Ok(resumed) => tracing::info!(resumed, "stale import apply jobs resumed"),
        Err(error) => tracing::warn!(%error, "stale import apply resume failed"),
    }
    match hr.resume_import_rollbacks().await {
        Ok(0) => {}
        Ok(resumed) => tracing::info!(resumed, "import rollback jobs resumed"),
        Err(error) => tracing::warn!(code = error.code, "import rollback resume failed"),
    }
    match hr.resume_setup_resets().await {
        Ok(0) => {}
        Ok(resumed) => tracing::info!(resumed, "start-over jobs resumed"),
        Err(error) => tracing::warn!(code = error.code, "start-over resume failed"),
    }
}
