// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::KernelError;
use uuid::Uuid;

use crate::{PgWorkflowRuntimeError, PgWorkflowRuntimeStore};

/// A held schedule-fire claim: the lock ends with its transaction, on
/// release, on drop, or when the connection closes.
///
/// shortcut: the claim's transaction is idle while the fire runs, so the
/// runtime role's 30 s idle-in-transaction timeout ends a longer fire's claim
/// early (the run key still keeps it to one run); move to a session lock on a
/// dedicated connection if fires ever run that long.
#[derive(Debug)]
pub struct ScheduleFireClaim(sqlx::Transaction<'static, sqlx::Postgres>);

impl ScheduleFireClaim {
    pub async fn release(self) {
        // A failed rollback closes the connection, which ends the lock too; it
        // also means the server already ended the claim, so say so.
        if let Err(err) = self.0.rollback().await {
            tracing::warn!(error = %err, "workflow schedules: fire claim had already ended before release");
        }
    }
}

impl PgWorkflowRuntimeStore {
    /// Claim one schedule's fire for this poller: a try-lock held on its own
    /// connection until the claim is released or dropped, so two pollers (an
    /// overlapping tick, or both colours during a release) never start and
    /// drive the same fire at once. `None` when another poller holds it; that
    /// poller starts and advances the fire, so the caller skips it.
    pub async fn claim_schedule_fire(
        &self,
        schedule_id: Uuid,
    ) -> Result<Option<ScheduleFireClaim>, KernelError> {
        let lost = |err: sqlx::Error| KernelError::from(PgWorkflowRuntimeError::from(err));
        let mut claim = self.pool.begin().await.map_err(lost)?;
        // rls-arming: ok an advisory lock keyed on the schedule id reads no tenant row
        let claimed: bool = sqlx::query_scalar(
            "SELECT pg_try_advisory_xact_lock(hashtextextended('workflow-schedule-fire:' || $1::text, 0))",
        )
        .bind(schedule_id)
        .fetch_one(&mut *claim)
        .await
        .map_err(lost)?;
        Ok(claimed.then_some(ScheduleFireClaim(claim)))
    }
}
