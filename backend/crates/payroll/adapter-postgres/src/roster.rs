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
#[macro_use]
mod unrecorded;
mod pay_kept;
mod unlisted;
pub(crate) use closed_sql::held_from;
use closed_sql::{
    ATTENDANCE_CHANGED_SQL, CHANGED_LINES_SQL, MONTH_OPEN_SQL, REFRESH_CLOSED_TIME_SQL,
    RETRACT_LEAVERS_SQL, RETURNED_LINES_SQL, REVIEW_WITHDRAWN_EXITS_SQL,
};
use pay_kept::ASK_ABOUT_KEPT_PAY_SQL;
pub(crate) use placement::place_lines_in_tx;
pub(crate) use projection::{RosterLine, live_lines_in_tx, projected_lines_in_tx};
use sql::MATERIALISE_ROSTER_SQL;
pub(crate) use unlisted::question_detail;
use unlisted::{ASK_ABOUT_UNLISTED_DAYS_SQL, UNLISTED_DAYS_CAME_UP_SQL};
use unrecorded::NO_ATTENDANCE_DAYS_SQL;
pub(crate) use unrecorded::unrecorded_days_in_tx;

/// Whether a line of the run reads closed attendance that was replaced, or reopened, since, or
/// someone it took out belongs on the run again.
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
/// by one until a close holds them, those it took out of the run, those put back, and those
/// left out though their person belongs on the run, because another run pays them.
#[derive(Debug, Clone, Default)]
pub struct ChangedAttendance {
    pub unheld: Vec<Uuid>,
    pub retracted: Vec<Uuid>,
    pub restored: Vec<Uuid>,
    pub paid_elsewhere: Vec<Uuid>,
}

/// Puts back the lines a changed close or a settlement took out whose person belongs on the run
/// again, placed where they work now. Their time may stop at a last day since withdrawn, so each
/// waits until the refresh finds a close that holds their whole attendance period. Returns the lines put back, and those another run pays.
async fn restore_returned_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
) -> Result<(Vec<Uuid>, Vec<Uuid>), sqlx::Error> {
    let candidates = sqlx::query_as::<_, (Uuid, bool)>(RETURNED_LINES_SQL).bind(run_id);
    if candidates.fetch_all(tx.as_mut()).await?.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    // Another group's close may be freezing the same person: wait for it, then look again.
    lock_entity_month_in_tx(tx, run_id).await?;
    let lines: Vec<(Uuid, bool)> = sqlx::query_as(RETURNED_LINES_SQL)
        .bind(run_id)
        .fetch_all(tx.as_mut())
        .await?;
    let (paid, back): (Vec<_>, Vec<_>) = lines.into_iter().partition(|(_, paid)| *paid);
    let ids = |lines: Vec<(Uuid, bool)>| lines.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    let (paid, back) = (ids(paid), ids(back));
    sqlx::query(
        "UPDATE payroll_draft_lines SET calculation_status = 'BLOCKED_LEGAL_GATE', \
           blockers = '[\"ATTENDANCE_NOT_CLOSED\"]'::jsonb, updated_at = now() WHERE id = ANY($1)",
    )
    .bind(&back)
    .execute(tx.as_mut())
    .await?;
    // An answer given while they were off the run did not look at their pay: ask again.
    sqlx::query(
        "UPDATE payroll_run_exceptions e SET status = 'OPEN', resolved_at = NULL, resolved_by = NULL, \
           resolved_reason = NULL, updated_at = now() FROM payroll_draft_lines l \
         WHERE l.id = ANY($1) AND e.run_id = l.run_id AND e.employee_id = l.employee_id \
           AND e.kind = 'OVERTIME_ALLOWANCE' AND e.status <> 'OPEN'",
    )
    .bind(&back)
    .execute(tx.as_mut())
    .await?;
    place_lines_in_tx(tx, org_id, run_id, Some(&back)).await?;
    Ok((back, paid))
}

/// Regular runs of one legal entity and month freeze their rosters one at a time, so each sees
/// whom the others already pay. Import and off-cycle runs have independent rosters.
pub(crate) async fn lock_entity_month_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll-roster:' || pg.legal_entity_id::text || ':' || r.attribution_month::text, 0))
         FROM payroll_draft_runs r JOIN pay_groups pg ON pg.org_id = r.org_id AND pg.id = r.pay_group_id
         WHERE r.id = $1 AND r.kind = 'REGULAR'",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Takes the same locks for the regular runs of `group`'s legal entity whose period may hold
/// `day`: a base period starts in its attribution month or the one before, on any day, so those
/// runs, made already or not, are attributed to the day's month or one beside it.
pub(crate) async fn lock_entity_months_around_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    group: Uuid,
    day: Date,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll-roster:' || m.legal_entity_id::text || ':' || m.month::text, 0))
         FROM (SELECT g.legal_entity_id, (date_trunc('month', $2::date) + make_interval(months => o))::date AS month
               FROM pay_groups g CROSS JOIN generate_series(-1, 1) o WHERE g.id = $1 ORDER BY o) m",
    )
    .bind(group)
    .bind(day)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// A month reopened and closed again since the run read it: each line takes the new close. The
/// calculation waits with `attendance_changed` while a month it read is open. Someone no longer
/// on the run's roster leaves it, as the roster retracts a leaver, and returns once they are on
/// it again; someone on it with no day of employment in the attendance period has no attendance
/// time.
pub(crate) async fn take_changed_attendance_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
) -> Result<ChangedAttendance, crate::lifecycle::LifecycleError> {
    let (restored, paid_elsewhere) = restore_returned_in_tx(tx, org_id, run_id).await?;
    if !attendance_changed_in_tx(tx, run_id).await? {
        return Ok(ChangedAttendance {
            restored,
            paid_elsewhere,
            ..Default::default()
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
    Ok(ChangedAttendance {
        unheld,
        retracted,
        restored,
        paid_elsewhere,
    })
}

/// Shows on the run whoever a paid settlement keeps off it though their exit was withdrawn: the
/// rest of their month is paid by nothing. Returns how many it adds.
pub(crate) async fn review_withdrawn_exits_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let added = sqlx::query(REVIEW_WITHDRAWN_EXITS_SQL).bind(run_id);
    Ok(added.execute(tx.as_mut()).await?.rows_affected())
}

/// Shows on the run the days of its pay group's people that neither it nor another run lists, or
/// that one lists without a record of the planned work.
/// Returns how many people it adds.
pub(crate) async fn ask_about_unlisted_days_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let added = sqlx::query(ASK_ABOUT_UNLISTED_DAYS_SQL).bind(run_id);
    Ok(added.execute(tx.as_mut()).await?.rows_affected())
}

/// Shows on the run whose recognised time changed while their entered pay stayed.
/// Returns how many people it adds or asks about again.
pub(crate) async fn ask_about_kept_pay_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let added = sqlx::query(ASK_ABOUT_KEPT_PAY_SQL).bind(run_id);
    Ok(added.execute(tx.as_mut()).await?.rows_affected())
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

/// Refuses while days that no run lists came up since the calculation: calculating again stores
/// the question, which this refusal undoes.
pub(crate) async fn refuse_days_not_listed_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), crate::lifecycle::LifecycleError> {
    ask_about_unlisted_days_in_tx(tx, run_id).await?;
    let (open, _) = crate::lifecycle::exception_counts_in_tx(tx, run_id).await?;
    if open == 0 {
        return Ok(());
    }
    Err(crate::lifecycle::LifecycleError::Refused(
        console_kernel_core::KernelError::conflict(
            "days that no run lists came up since the calculation; calculate the run again",
        )
        .with_code("days_not_listed"),
    ))
}

/// Whether the run must be calculated again before anyone can approve it.
pub(crate) async fn outdated_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(attendance_changed_in_tx(tx, run_id).await?
        || crate::lifecycle::open_time::unasked_in_tx(tx, run_id).await?
        || sqlx::query_scalar(UNLISTED_DAYS_CAME_UP_SQL)
            .bind(run_id)
            .fetch_one(tx.as_mut())
            .await?)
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
    placement::place_lines_in_tx(tx, org_id, run_id, None).await?;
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
        placement::place_lines_in_tx(tx, org, run_id, None).await?;
    }
    Ok(())
}
