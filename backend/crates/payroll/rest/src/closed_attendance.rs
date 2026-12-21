// SPDX-License-Identifier: LicenseRef-Proprietary
//! The closed attendance a payroll close reads: before the close judges or freezes its
//! roster, the snapshots of the months in the run's attendance period are brought up to
//! date in the same transaction.

use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::lifecycle::{self, ClosePreflight};
use console_platform_authz::Feature;
use console_platform_db::with_org_rollback;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::RestError;
use crate::access::require_run_in_tx;

async fn ensure_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
) -> Result<(), RestError> {
    let period: Option<(Date, Date)> = sqlx::query_as(
        "SELECT COALESCE(variable_period_start, period_start), COALESCE(variable_period_end, period_end) \
         FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(|e| RestError::from_lifecycle(e.into()))?;
    let Some((first, last)) = period else {
        return Ok(());
    };
    console_attendance_adapter_postgres::ensure_close_snapshots(
        tx,
        *org.as_uuid(),
        first,
        last,
        *actor.as_uuid(),
    )
    .await
    .map_err(|e| RestError::from_lifecycle(crate::run_calculation::attendance_error(e)))
}

/// The snapshots the close would take for the run's attendance period, taken in the read's own
/// transaction, which rolls back; returns their months.
async fn pending_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
) -> Result<Vec<Date>, RestError> {
    let period: Option<(Date, Date)> = sqlx::query_as(
        "SELECT COALESCE(variable_period_start, period_start), COALESCE(variable_period_end, period_end) \
         FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(|e| RestError::from_lifecycle(e.into()))?;
    let Some((first, last)) = period else {
        return Ok(Vec::new());
    };
    console_attendance_adapter_postgres::preview_close_snapshots(
        tx,
        *org.as_uuid(),
        first,
        last,
        *actor.as_uuid(),
    )
    .await
    .map_err(|e| RestError::from_lifecycle(crate::run_calculation::attendance_error(e)))
}

/// The close verdict as the close would reach it, without taking a month lock. Its
/// transaction always rolls back: a read keeps no snapshot and no roster.
pub(crate) async fn preflight(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
) -> Result<Option<ClosePreflight>, RestError> {
    with_org_rollback::<_, Option<ClosePreflight>, RestError>(pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
            let pending = pending_in_tx(tx, org, actor, run_id).await?;
            lifecycle::close_preflight_pending_in_tx(tx, run_id, &pending)
                .await
                .map_err(RestError::from_lifecycle)
        })
    })
    .await
}

/// The attendance close of a run, on snapshots brought up to date in its transaction.
pub(crate) async fn close_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
) -> Result<Value, RestError> {
    ensure_in_tx(tx, org, actor, run_id).await?;
    lifecycle::close_attendance_in_tx(tx, run_id, *actor.as_uuid(), OffsetDateTime::now_utc())
        .await
        .map_err(RestError::from_lifecycle)
}
