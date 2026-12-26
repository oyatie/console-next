//! Realtime hub wiring.

use crate::AppConfig;
use crate::http::release_gate::LEAVE_APPROVAL;
use crate::state::DatabaseDependency;
use console_kernel_core::OrgId;
use console_platform_realtime::{LeaveReadersFuture, PgRealtimeHub};
use sqlx::{PgPool, Postgres, Transaction};
use std::sync::Arc;
use uuid::Uuid;

/// Who may read a leave request, as the leave adapter tells it.
fn leave_readers<'a>(
    tx: &'a mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &'a [Uuid],
    requests: &'a [Uuid],
) -> LeaveReadersFuture<'a> {
    Box::pin(async move {
        Ok(console_leave_adapter_postgres::decisions::readers(tx, org, accounts, requests).await?)
    })
}

/// While leave approval is not released, nobody is told of leave and nobody is asked who may read it.
pub fn realtime_hub(pool: &PgPool, config: &AppConfig) -> Arc<PgRealtimeHub> {
    let hub = PgRealtimeHub::new(pool.clone(), config.realtime.clone());
    let released = config.release_toggles.iter().any(|on| on == LEAVE_APPROVAL);
    Arc::new(if released {
        hub.with_leave_readers(leave_readers)
    } else {
        hub
    })
}

pub(crate) fn realtime_hub_from_database(
    database: &DatabaseDependency,
    config: &AppConfig,
) -> Option<Arc<PgRealtimeHub>> {
    match database {
        DatabaseDependency::Postgres(pool) => Some(realtime_hub(pool, config)),
        DatabaseDependency::NotConfigured => None,
    }
}
