// SPDX-License-Identifier: LicenseRef-Proprietary
//! Materialise a payroll run's roster: a pay-group run lists its group's members,
//! an import run the people the governed import ledger declares for its period.

use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

#[macro_use]
mod closed_sql;
#[macro_use]
mod placement;
#[macro_use]
mod sql;
mod projection;
use closed_sql::{
    ATTENDANCE_CHANGED_SQL, CHANGED_LINES_SQL, MONTH_OPEN_SQL, NO_ATTENDANCE_DAYS_SQL,
    REFRESH_CLOSED_TIME_SQL, RETRACT_LEAVERS_SQL,
};
pub(crate) use placement::place_lines_in_tx;
pub(crate) use projection::{RosterLine, live_lines_in_tx, projected_lines_in_tx};
use sql::MATERIALISE_ROSTER_SQL;

/// Whether a line of the run reads closed attendance that was replaced, or reopened, since.
pub(crate) async fn attendance_changed_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(ATTENDANCE_CHANGED_SQL)
        .bind(run_id)
        .fetch_one(tx.as_mut())
        .await
}

/// The lines a changed close leaves: those it does not hold, which the calculation refuses one
/// by one until a close holds them, and those it took out of the run.
pub(crate) struct ChangedAttendance {
    pub unheld: Vec<Uuid>,
    pub retracted: Vec<Uuid>,
}

/// A month reopened and closed again since the run read it: each line takes the new close. The
/// calculation waits with `attendance_changed` while a month it read is open. Someone no longer
/// on the run's roster leaves it, as the roster retracts a leaver; someone on it with no day of
/// employment in the attendance period has no attendance time.
pub(crate) async fn take_changed_attendance_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
) -> Result<ChangedAttendance, crate::lifecycle::LifecycleError> {
    if !attendance_changed_in_tx(tx, run_id).await? {
        return Ok(ChangedAttendance {
            unheld: Vec::new(),
            retracted: Vec::new(),
        });
    }
    // Taken before the refresh, which makes a line the new close holds current again.
    let changed: Vec<Uuid> = sqlx::query_scalar(CHANGED_LINES_SQL)
        .bind(run_id)
        .fetch_all(tx.as_mut())
        .await?;
    sqlx::query(REFRESH_CLOSED_TIME_SQL)
        .bind(org_id)
        .bind(run_id)
        .execute(tx.as_mut())
        .await?;
    let open: bool = sqlx::query_scalar(MONTH_OPEN_SQL)
        .bind(run_id)
        .fetch_one(tx.as_mut())
        .await?;
    if open {
        return Err(attendance_changed());
    }
    let mut retracted: Vec<Uuid> = sqlx::query_scalar(RETRACT_LEAVERS_SQL)
        .bind(&changed)
        .fetch_all(tx.as_mut())
        .await?;
    retracted.sort_unstable();
    sqlx::query(NO_ATTENDANCE_DAYS_SQL)
        .bind(run_id)
        .execute(tx.as_mut())
        .await?;
    let unheld = sqlx::query_scalar(CHANGED_LINES_SQL)
        .bind(run_id)
        .fetch_all(tx.as_mut())
        .await?;
    Ok(ChangedAttendance { unheld, retracted })
}

/// The refusal while a run reads closed attendance that changed: calculate again once the
/// month is closed again.
pub(crate) fn attendance_changed() -> crate::lifecycle::LifecycleError {
    crate::lifecycle::LifecycleError::Refused(
        console_kernel_core::KernelError::conflict(
            "the closed attendance this run read has changed; close the month again and recalculate",
        )
        .with_code("attendance_changed"),
    )
}

/// Statuses a run may be closed from, and so the only ones whose lines may be
/// written.
pub(crate) const CLOSEABLE: [&str; 3] = ["STAGED", "BLOCKED_LEGAL_GATE", "READY_FOR_REVIEW"];

/// Materialise the roster for `run_id`: a pay-group run's members, or an import
/// run's people with material declared for exactly this pay period, each placed
/// as of the period end.
pub async fn materialise_roster_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    period_start: Date,
    period_end: Date,
) -> Result<u64, sqlx::Error> {
    // The lock serialises staging with close and calculate.
    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM payroll_draft_runs WHERE org_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    if !status.is_some_and(|status| CLOSEABLE.contains(&status.as_str())) {
        return Ok(0);
    }
    let written: i64 = sqlx::query_scalar(MATERIALISE_ROSTER_SQL)
        .bind(org_id)
        .bind(run_id)
        .bind(period_start)
        .bind(period_end)
        .fetch_one(tx.as_mut())
        .await?;
    placement::place_lines_in_tx(tx, org_id, run_id).await?;
    Ok(u64::try_from(written).unwrap_or(0))
}

/// Brings an open run's lines up to date with People before its roster is judged.
pub(crate) async fn refresh_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), sqlx::Error> {
    let run: Option<(Uuid, Date, Date, bool, String)> = sqlx::query_as(
        "SELECT org_id, period_start, period_end, pay_group_id IS NOT NULL, status \
         FROM payroll_draft_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some((org, start, end, of_group, status)) = run else {
        return Ok(());
    };
    if !CLOSEABLE.contains(&status.as_str()) {
        return Ok(());
    }
    if of_group {
        materialise_roster_in_tx(tx, org, run_id, start, end).await?;
    } else {
        placement::place_lines_in_tx(tx, org, run_id).await?;
    }
    Ok(())
}
