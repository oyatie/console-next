// SPDX-License-Identifier: LicenseRef-Proprietary
//! Close preflight and attendance close.
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use time::format_description::well_known::Iso8601;
use uuid::Uuid;

use super::{
    ClosePreflight, LifecycleError, PreflightCheck, RunHead, invalid_state, json_internal, run_head,
};
use crate::roster::{CLOSEABLE, refresh_in_tx};

#[path = "close_lock.rs"]
mod close_lock;

/// Cap on per-check blocking refs returned by the preflight (the note carries
/// the full count).
const PREFLIGHT_REF_CAP: i64 = 50;

/// The run's live lines with no attendance material: no imported attendance rows, and some
/// day of the attendance period (the variable period, else the run period) within the
/// person's employment that no current close snapshot holds. A read judges as the close
/// will: `$2` are the current snapshots the close would replace or retire, and `$3`/`$4` the
/// person-days its new snapshots would hold.
macro_rules! missing_attendance_sql {
    () => {
        "SELECT l.id, l.employee_company, l.employee_display_name \
    FROM payroll_draft_lines l \
    JOIN payroll_draft_runs r ON r.org_id = l.org_id AND r.id = l.run_id \
    JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id \
    LEFT JOIN (SELECT p.employee_id, array_agg(p.work_date) AS dates \
               FROM unnest($3::uuid[], $4::date[]) AS p(employee_id, work_date) GROUP BY p.employee_id) pv \
      ON pv.employee_id = l.employee_id \
    WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' \
      AND l.attendance_source_row_count = 0 AND l.attendance_event_count = 0 \
      AND EXISTS (SELECT 1 FROM generate_series( \
            GREATEST(COALESCE(r.variable_period_start, r.period_start), COALESCE(e.hire_on, r.period_start - 366)), \
            LEAST(COALESCE(r.variable_period_end, r.period_end), COALESCE(e.exit_on, r.period_end + 366)), \
            interval '1 day') d \
          WHERE NOT (d::date = ANY(COALESCE(pv.dates, '{}'::date[]))) \
            AND NOT EXISTS (SELECT 1 FROM attendance_close_snapshot_days sd \
            JOIN attendance_close_snapshots s ON s.org_id = sd.org_id AND s.id = sd.snapshot_id \
            WHERE s.superseded_at IS NULL AND s.id <> ALL($2::uuid[]) AND sd.org_id = l.org_id \
              AND sd.employee_id = l.employee_id AND sd.work_date = d::date))"
    };
}
const MISSING_COUNT_SQL: &str = concat!("SELECT COUNT(*) FROM (", missing_attendance_sql!(), ") m");
const MISSING_REFS_SQL: &str = concat!(
    "SELECT m.id FROM (",
    missing_attendance_sql!(),
    ") m WHERE m.id = ANY($6) ORDER BY m.employee_company, m.employee_display_name LIMIT $5"
);

/// What the close would change in the attendance snapshots, worked out by a read without
/// writing them: the months it would snapshot, the current snapshots it would replace or
/// retire, and the person-days (`employees[i]` on `dates[i]`) its new snapshots would hold.
#[derive(Debug, Clone, Default)]
pub struct PendingSnapshots {
    pub months: Vec<time::Date>,
    pub retired: Vec<Uuid>,
    pub employees: Vec<Uuid>,
    pub dates: Vec<time::Date>,
}

/// The three preflight checks derivable from real tables today:
/// attendance-material coverage per line of a defined roster, an active payroll
/// period lock covering the run period, and (soft warn) pending leave requests
/// overlapping the period. `can_close` is the AND of the hard checks.
pub async fn close_preflight_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Option<ClosePreflight>, LifecycleError> {
    close_preflight_pending_in_tx(tx, run_id, &PendingSnapshots::default()).await
}

/// The verdict a read gives, judged on the snapshots the close would take (`pending`): the
/// attendance check names those months.
pub async fn close_preflight_pending_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    pending: &PendingSnapshots,
) -> Result<Option<ClosePreflight>, LifecycleError> {
    // Locked before `saved` is read, so a line committed by a writer it waited on is saved.
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Ok(None);
    };
    // The verdict judges the roster the close would write; the savepoint keeps
    // that roster unsaved, so a read never changes the register.
    // shortcut: each read rewrites every member line, then discards it, and holds
    // the run's row lock meanwhile; skip unchanged rows in the upsert if polling
    // ever shows as table bloat or close waiting on readers.
    let saved = saved_lines(tx, run_id).await?;
    sqlx::query("SAVEPOINT close_preflight")
        .execute(tx.as_mut())
        .await?;
    refresh_in_tx(tx, run_id).await?;
    let verdict = preflight_for(tx, &run, &saved, pending).await?;
    sqlx::query("ROLLBACK TO SAVEPOINT close_preflight")
        .execute(tx.as_mut())
        .await?;
    Ok(Some(verdict))
}

async fn saved_lines(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<Uuid>, LifecycleError> {
    Ok(
        sqlx::query_scalar("SELECT id FROM payroll_draft_lines WHERE run_id = $1")
            .bind(run_id)
            .fetch_all(tx.as_mut())
            .await?,
    )
}

/// `saved` are the run's lines before the refresh: only they may be fix-links,
/// since a line the refresh adds is rolled back with the read or the refused
/// close, and its id would link to nothing. The note still counts it.
async fn preflight_for(
    tx: &mut Transaction<'_, Postgres>,
    run: &RunHead,
    saved: &[Uuid],
    pending: &PendingSnapshots,
) -> Result<ClosePreflight, LifecycleError> {
    // 1. Every roster line must carry attendance material: imported source rows or
    //    direct events, or closed attendance for every day of the run's attendance
    //    period the person was employed. Lines without any are the blocking refs
    //    (fix-links). A VOID line is someone no longer on the roster.
    let missing_total: i64 = sqlx::query_scalar(MISSING_COUNT_SQL)
        .bind(run.id)
        .bind(&pending.retired)
        .bind(&pending.employees)
        .bind(&pending.dates)
        .fetch_one(tx.as_mut())
        .await?;
    let missing_refs: Vec<Uuid> = sqlx::query_scalar(MISSING_REFS_SQL)
        .bind(run.id)
        .bind(&pending.retired)
        .bind(&pending.employees)
        .bind(&pending.dates)
        .bind(PREFLIGHT_REF_CAP)
        .bind(saved)
        .fetch_all(tx.as_mut())
        .await?;
    // A run with NO lines had `missing_total == 0` and so passed this check
    // vacuously: `COUNT(*) WHERE ... = 0` over an empty roster is 0, and 0 == 0.
    // Since `can_close` is the AND of the hard checks, an empty run closed on the
    // period lock alone, took an "attendance source secured" attestation over
    // zero evidence, and carried on down the lifecycle. A guard that examines no
    // subject must fail, not pass -- the same rule this repository already
    // applies to the canonical enforcement floor and the preflight gate sweep.
    let roster_total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payroll_draft_lines WHERE run_id = $1 AND calculation_status <> 'VOID'",
    )
    .bind(run.id)
    .fetch_one(tx.as_mut())
    .await?;
    // A regular run's roster is defined when its legal entity has one pay group,
    // or when every active entity member overlapping the period has a pay-group assignment.
    let group_ctx: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT r.org_id, g.legal_entity_id FROM payroll_draft_runs r \
         JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id \
         WHERE r.id = $1 AND r.kind = 'REGULAR'",
    )
    .bind(run.id)
    .fetch_optional(tx.as_mut())
    .await?;
    // Every check judges the same days: the attendance period the lines' time comes from.
    let (first, last) = close_lock::attendance_period(tx, run.id).await?;
    let undefined = if let (Some((org_id, le_id)), Some(pg_id)) = (group_ctx, run.pay_group_id) {
        crate::pay_groups::run_preview::entity_roster_ambiguous_in_tx(
            tx,
            org_id,
            le_id,
            pg_id,
            run.period_start,
            run.period_end,
        )
        .await?
    } else {
        false
    };
    let mut attendance = PreflightCheck {
        key: "attendance_material",
        label_ko: "근태 원천 확보",
        ok: !undefined && roster_total > 0 && missing_total == 0,
        warn: false,
        note: if undefined {
            // The cause, as the code the run create refuses with.
            Some("pay_group_roster_ambiguous".to_owned())
        } else if roster_total == 0 {
            // Distinct from the missing-material note: nothing to attest is a
            // different problem from someone lacking attendance, and an attestor
            // reading "attendance source missing: 0 people" would reasonably
            // read it as clean.
            Some("roster_empty".to_owned())
        } else {
            (missing_total > 0).then(|| format!("attendance_missing:{missing_total}"))
        },
        // No line is the fix while membership itself is unknown.
        blocking_refs: if undefined { Vec::new() } else { missing_refs },
    };
    if attendance.ok && !pending.months.is_empty() {
        let months: Vec<String> = pending
            .months
            .iter()
            .map(|m| close_lock::months_of(*m, *m))
            .collect();
        attendance.warn = true;
        attendance.note = Some(format!("snapshot_pending:{}", months.join(",")));
    }

    // 2. Active payroll period locks (tenant-wide or scoped to this pay group) must cover
    //    every day of the attendance period between them: a period that straddles two
    //    months is covered by the two months' locks. Where attendance is closed for every
    //    line but no lock covers some days (workplace closes make none), a pay-group run's
    //    close locks them for its pay group.
    let gap = close_lock::uncovered(tx, run.pay_group_id, (first, last)).await?;
    let locked_at_close = match gap {
        Some(span) => {
            run.pay_group_id.is_some()
                && attendance.ok
                && close_lock::closed(tx, run.id, span).await?
        }
        None => false,
    };
    let period_lock = PreflightCheck {
        key: "period_lock",
        label_ko: "급여 기간 동결",
        ok: gap.is_none() || locked_at_close,
        warn: locked_at_close,
        note: if locked_at_close {
            Some("pay_group_lock_at_close".to_owned())
        } else {
            gap.map(|(start, end)| format!("period_uncovered:{start}:{end}"))
        },
        blocking_refs: Vec::new(),
    };

    // 3. Soft warn: pending leave requests overlapping the period may still
    //    change attendance figures. Never blocks — surfaced for the attestor.
    let pending_leave: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leave_requests \
         WHERE status = 'pending' AND start_date <= $1 AND end_date >= $2 \
         ORDER BY start_date LIMIT $3",
    )
    .bind(last)
    .bind(first)
    .bind(PREFLIGHT_REF_CAP)
    .fetch_all(tx.as_mut())
    .await?;
    let leave = PreflightCheck {
        key: "pending_leave",
        label_ko: "미결 휴가 신청",
        ok: true,
        warn: !pending_leave.is_empty(),
        note: (!pending_leave.is_empty()).then(|| format!("leave_pending:{}", pending_leave.len())),
        blocking_refs: pending_leave,
    };

    // 4. Soft warn: unclosed branch attendance months surface for operator acknowledgement without blocking close.
    let unclosed_branches: Vec<Uuid> = sqlx::query_scalar(
        "SELECT b.id FROM branches b \
         WHERE EXISTS (SELECT 1 FROM generate_series(date_trunc('month', $1::date), $3::date, interval '1 month') m \
             WHERE NOT EXISTS (SELECT 1 FROM attendance_month_closes amc \
               WHERE amc.org_id = b.org_id AND amc.month = m::date \
                 AND (amc.branch_id IS NULL OR amc.branch_id = b.id))) \
         ORDER BY b.id LIMIT $2",
    )
    .bind(first)
    .bind(PREFLIGHT_REF_CAP)
    .bind(last)
    .fetch_all(tx.as_mut())
    .await?;
    let mut checks = vec![attendance, period_lock, leave];
    if !unclosed_branches.is_empty() {
        let count = unclosed_branches.len();
        checks.push(PreflightCheck {
            key: "workplace_attendance_close",
            label_ko: "workplace_attendance_close",
            ok: true,
            warn: true,
            // The months named are the attendance period's, the variable month for arrears.
            note: Some(format!(
                "unclosed_workplaces:{count}:{}",
                close_lock::months_of(first, last)
            )),
            blocking_refs: unclosed_branches,
        });
    }

    let can_close = checks[0].ok && checks[1].ok;
    Ok(ClosePreflight { checks, can_close })
}

pub async fn close_attendance_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
    now: OffsetDateTime,
) -> Result<Value, LifecycleError> {
    // Acquire the same lock as membership and freeze writers before locking the run row.
    let org: Option<Uuid> = sqlx::query_scalar(
        "SELECT org_id FROM payroll_draft_runs WHERE id=$1 AND kind='REGULAR' AND pay_group_id IS NOT NULL"
    ).bind(run_id).fetch_optional(tx.as_mut()).await?;
    if let Some(org) = org {
        console_platform_db::lock_period_lock_key(
            tx,
            console_platform_db::PeriodLockDomain::Payroll,
            org,
        )
        .await?;
    }
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if !CLOSEABLE.contains(&run.status.as_str()) {
        return Err(invalid_state("close attendance for", &run.status));
    }
    // Different regular runs for one entity and month must see each other's committed
    // rosters before freezing. Import runs and off-cycle runs have independent rosters.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll-roster:' || pg.legal_entity_id::text || ':' || r.attribution_month::text, 0))
         FROM payroll_draft_runs r JOIN pay_groups pg ON pg.org_id = r.org_id AND pg.id = r.pay_group_id
         WHERE r.id = $1 AND r.kind = 'REGULAR'",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    let saved = saved_lines(tx, run_id).await?;
    // The last write to the lines: from ATTENDANCE_CLOSED on nothing rewrites them.
    refresh_in_tx(tx, run_id).await?;
    // Recomputed HERE, inside the closing transaction, behind the run's
    // FOR UPDATE lock — never read back from a verdict computed earlier
    // (`close_receipt` is the attestation record this close writes, never an
    // input to it). A verdict trusted later is a TOCTOU hole.
    let preflight = preflight_for(tx, &run, &saved, &PendingSnapshots::default()).await?;
    if !preflight.can_close {
        return Err(LifecycleError::PreflightBlocked(preflight));
    }
    if let Some(group) = run.pay_group_id {
        close_lock::lock_uncovered_in_tx(tx, run_id, group, actor).await?;
    }

    let receipt = json!({
        "checks": serde_json::to_value(&preflight.checks).map_err(json_internal)?,
        "attested_by": actor,
        "attested_at": now.format(&Iso8601::DEFAULT).map_err(|err| {
            LifecycleError::Validation(format!("failed to format attestation time: {err}"))
        })?,
    });
    sqlx::query(
        "UPDATE payroll_draft_runs \
         SET status = 'ATTENDANCE_CLOSED', close_receipt = $2, updated_at = now() \
         WHERE id = $1",
    )
    .bind(run_id)
    .bind(&receipt)
    .execute(tx.as_mut())
    .await?;
    Ok(receipt)
}
