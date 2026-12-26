//! Realtime hub wiring.

use crate::state::DatabaseDependency;
use console_kernel_core::OrgId;
use console_platform_realtime::{LeaveReadersFuture, PgRealtimeHub, RealtimeHubConfig};
use sqlx::{PgPool, Postgres, Transaction};
use std::sync::Arc;
use uuid::Uuid;

/// Who may read a leave request, as the leave adapter tells it.
pub fn leave_readers<'a>(
    tx: &'a mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &'a [Uuid],
    requests: &'a [Uuid],
) -> LeaveReadersFuture<'a> {
    Box::pin(async move {
        Ok(console_leave_adapter_postgres::decisions::readers(tx, org, accounts, requests).await?)
    })
}

pub(crate) fn realtime_hub(pool: &PgPool, config: RealtimeHubConfig) -> Arc<PgRealtimeHub> {
    Arc::new(PgRealtimeHub::new(pool.clone(), config).with_leave_readers(leave_readers))
}

pub(crate) fn realtime_hub_from_database(
    database: &DatabaseDependency,
    config: RealtimeHubConfig,
) -> Option<Arc<PgRealtimeHub>> {
    match database {
        DatabaseDependency::Postgres(pool) => Some(realtime_hub(pool, config)),
        DatabaseDependency::NotConfigured => None,
    }
}
