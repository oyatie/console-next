// SPDX-License-Identifier: LicenseRef-Proprietary
//! The closed attendance a payroll close reads: before the close judges or freezes its
//! roster, and before a calculation takes closed attendance that changed, the snapshots of
//! the months in the run's attendance period are brought up to date in the same transaction.

use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::lifecycle::close::PendingSnapshots;
use console_payroll_adapter_postgres::lifecycle::{self, ClosePreflight};
use console_platform_authz::Feature;
use console_platform_db::with_org_snapshot;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::RestError;
use crate::access::require_run_in_tx;

/// The run's attendance period: the variable period, else the run period.
async fn attendance_period(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Option<(Date, Date)>, RestError> {
    sqlx::query_as(
        "SELECT COALESCE(variable_period_start, period_start), COALESCE(variable_period_end, period_end) \
         FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(|e| RestError::from_lifecycle(e.into()))
}

fn closed_attendance_error(
    err: console_attendance_adapter_postgres::ScheduleStoreError,
) -> RestError {
    tracing::error!(error = %err, "closed attendance read failed");
    RestError::from_lifecycle(lifecycle::LifecycleError::from(sqlx::Error::Protocol(
        "closed attendance read failed".into(),
    )))
}

/// Brings the snapshots of the run's attendance months up to date, under their month locks.
pub(crate) async fn ensure_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
) -> Result<(), RestError> {
    let Some((first, last)) = attendance_period(tx, run_id).await? else {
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
    .map_err(closed_attendance_error)?;
    // The run also asks about the days of its group's last approved one.
    let since: Option<Date> = sqlx::query_scalar(
        "SELECT COALESCE(p.variable_period_start, p.period_start) FROM payroll_draft_runs r \
         JOIN payroll_draft_runs p ON p.org_id = r.org_id AND p.pay_group_id = r.pay_group_id AND p.kind = r.kind \
          AND p.period_end < r.period_start AND p.status IN ('APPROVED', 'DISBURSEMENT_SCHEDULED', 'PAID', 'ISSUED') \
         WHERE r.id = $1 ORDER BY p.period_end DESC LIMIT 1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(|e| RestError::from_lifecycle(e.into()))?;
    let first = since.map_or(first, |since| since.min(first));
    console_attendance_adapter_postgres::fill_planned_minutes(tx, first, last)
        .await
        .map_err(closed_attendance_error)
}

/// What the close would change in the snapshots of the run's attendance period, read without
/// writing them.
async fn pending_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    run_id: Uuid,
) -> Result<PendingSnapshots, RestError> {
    let Some((first, last)) = attendance_period(tx, run_id).await? else {
        return Ok(PendingSnapshots::default());
    };
    let preview = console_attendance_adapter_postgres::preview_close_snapshots(
        tx,
        *org.as_uuid(),
        first,
        last,
    )
    .await
    .map_err(closed_attendance_error)?;
    Ok(PendingSnapshots {
        months: preview.months,
        retired: preview.retired,
        employees: preview.employees,
        dates: preview.dates,
    })
}

/// The close verdict as the close would reach it, read from one snapshot in a read-only
/// transaction: the database refuses a row lock or a write, so a read neither waits on a close
/// nor holds one up.
pub(crate) async fn preflight(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
) -> Result<Option<ClosePreflight>, RestError> {
    with_org_snapshot::<_, Option<ClosePreflight>, RestError>(pool, org, move |tx| {
        Box::pin(async move {
            require_run_in_tx(tx, org, actor, Feature::PayrollRunRead, run_id).await?;
            let pending = pending_in_tx(tx, org, run_id).await?;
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
