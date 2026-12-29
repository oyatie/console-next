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
use crate::roster::{CLOSEABLE, RosterLine, held_from, refresh_in_tx};

#[path = "close_lock.rs"]
mod close_lock;

/// Cap on per-check blocking refs returned by the preflight (the note carries
/// the full count).
const PREFLIGHT_REF_CAP: i64 = 50;

/// Of the roster's lines with no imported attendance rows or events (`$2` people, `$3` line
/// ids, `$4` companies, `$5` names), those with some day of the run's attendance period (the
/// variable period, else the run period) that attendance can hold of the person and no current close
/// snapshot holds, in fix-link order. A read judges as the close will: `$6` are the current
/// snapshots the close would replace or retire, and `$7`/`$8` the person-days its new snapshots
/// would hold.
///
/// Each person's held days are counted once, by person and date: asked day by day, the snapshots
/// were read again for every one of them.
const MISSING_ATTENDANCE_SQL: &str = concat!(
    "WITH period AS MATERIALIZED ( \
        SELECT org_id, COALESCE(variable_period_start, period_start) AS first, \
               COALESCE(variable_period_end, period_end) AS last, \
               ARRAY(SELECT id FROM attendance_close_snapshots s \
                     WHERE s.org_id = r.org_id AND s.superseded_at IS NULL AND s.id <> ALL($6::uuid[]) \
                       AND s.month BETWEEN COALESCE(r.variable_period_start, r.period_start) - 30 \
                                       AND COALESCE(r.variable_period_end, r.period_end)) AS kept \
        FROM payroll_draft_runs r WHERE id = $1 \
    ), pending AS MATERIALIZED ( \
        SELECT p.employee_id, array_agg(p.work_date) AS dates \
        FROM unnest($7::uuid[], $8::date[]) AS p(employee_id, work_date) GROUP BY p.employee_id \
    ), roster AS MATERIALIZED ( \
        SELECT l.*, e.org_id, r.kept, pv.dates, ",
    held_from!("r.first"),
    " AS first, LEAST(r.last, e.exit_on) AS last \
        FROM period r \
        CROSS JOIN unnest($2::uuid[], $3::uuid[], $4::text[], $5::text[]) AS l(employee_id, id, company, name) \
        JOIN employees e ON e.org_id = r.org_id AND e.id = l.employee_id \
        LEFT JOIN pending pv ON pv.employee_id = l.employee_id \
    ) \
    SELECT l.id FROM roster l \
    CROSS JOIN LATERAL (SELECT count(*) AS days FROM ( \
        SELECT sd.work_date FROM attendance_close_snapshot_days sd \
        WHERE sd.org_id = l.org_id AND sd.employee_id = l.employee_id \
          AND sd.work_date BETWEEN l.first AND l.last AND sd.snapshot_id = ANY(l.kept) \
        UNION \
        SELECT d FROM unnest(l.dates) d WHERE d BETWEEN l.first AND l.last) held) held \
    WHERE held.days < l.last - l.first + 1 \
    ORDER BY l.company, l.name"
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

/// The verdict a read gives, judged on the roster the close would write and the snapshots it
/// would take (`pending`, whose months the attendance check names). The read takes no row lock
/// and writes nothing, so it never holds a close up nor waits on one; the close judges again
/// under its own locks.
pub async fn close_preflight_pending_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    pending: &PendingSnapshots,
) -> Result<Option<ClosePreflight>, LifecycleError> {
    let Some(run) = run_head(tx, run_id, false).await? else {
        return Ok(None);
    };
    let roster = crate::roster::projected_lines_in_tx(tx, run_id).await?;
    Ok(Some(preflight_for(tx, &run, &roster, pending).await?))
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

/// Only a line the register holds (`RosterLine::id`) may be a fix-link: a line a read projects,
/// or a refused close adds and rolls back, would link to nothing. The note still counts it.
async fn preflight_for(
    tx: &mut Transaction<'_, Postgres>,
    run: &RunHead,
    roster: &[RosterLine],
    pending: &PendingSnapshots,
) -> Result<ClosePreflight, LifecycleError> {
    // 1. Every roster line must carry attendance material: imported source rows or
    //    direct events, or closed attendance for every day of the run's attendance
    //    period the person was employed. Lines without any are the blocking refs
    //    (fix-links). A VOID line is someone no longer on the roster.
    let bare: Vec<&RosterLine> = roster.iter().filter(|line| !line.material).collect();
    let people: Vec<Option<Uuid>> = bare.iter().map(|l| l.employee_id).collect();
    let missing: Vec<Option<Uuid>> = sqlx::query_scalar(MISSING_ATTENDANCE_SQL)
        .bind(run.id)
        .bind(&people)
        .bind(bare.iter().map(|l| l.id).collect::<Vec<_>>())
        .bind(bare.iter().map(|l| l.company.as_str()).collect::<Vec<_>>())
        .bind(bare.iter().map(|l| l.name.as_str()).collect::<Vec<_>>())
        .bind(&pending.retired)
        .bind(&pending.employees)
        .bind(&pending.dates)
        .fetch_all(tx.as_mut())
        .await?;
    let missing_total = missing.len();
    let missing_refs: Vec<Uuid> = missing
        .into_iter()
        .flatten()
        .take(usize::try_from(PREFLIGHT_REF_CAP).unwrap_or(usize::MAX))
        .collect();
    // A run with NO lines had `missing_total == 0` and so passed this check
    // vacuously: `COUNT(*) WHERE ... = 0` over an empty roster is 0, and 0 == 0.
    // Since `can_close` is the AND of the hard checks, an empty run closed on the
    // period lock alone, took an "attendance source secured" attestation over
    // zero evidence, and carried on down the lifecycle. A guard that examines no
    // subject must fail, not pass -- the same rule this repository already
    // applies to the canonical enforcement floor and the preflight gate sweep.
    let roster_total = roster.len();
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
    let gaps = close_lock::uncovered(tx, run.pay_group_id, (first, last)).await?;
    let locked_at_close = !gaps.is_empty()
        && run.pay_group_id.is_some()
        && attendance.ok
        && close_lock::closed(tx, run.id, &gaps).await?;
    let period_lock = PreflightCheck {
        key: "period_lock",
        label_ko: "급여 기간 동결",
        ok: gaps.is_empty() || locked_at_close,
        warn: locked_at_close,
        note: if locked_at_close {
            Some("pay_group_lock_at_close".to_owned())
        } else {
            close_lock::uncovered_note(&gaps)
        },
        blocking_refs: Vec::new(),
    };

    // 3. Soft warn: pending leave requests overlapping the period may still
    //    change attendance figures, up to the person's last day of work.
    //    Never blocks — surfaced for the attestor.
    let pending_leave: Vec<Uuid> = sqlx::query_scalar(
        "SELECT lr.id FROM leave_requests lr \
         JOIN employees e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
         WHERE lr.status = 'pending' AND lr.start_date <= LEAST($1, e.exit_on) \
           AND LEAST(lr.end_date, e.exit_on) >= $2 \
         ORDER BY lr.start_date LIMIT $3",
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

    // 5. Planned days the close holds without a record, and days before a first placement: the calculation asks about those that
    //    have passed, and the next run about those still to come. Neither asks about fixed
    //    monthly pay, nor about someone whose wage unit nothing says.
    let everyone: Vec<Option<Uuid>> = roster.iter().map(|line| line.employee_id).collect();
    let unrecorded =
        crate::roster::unrecorded_days_in_tx(tx, run.id, &everyone, &people, &pending.retired)
            .await?;
    checks.extend(unrecorded.into_iter().map(|found| PreflightCheck {
        key: "unrecorded_days",
        label_ko: "unrecorded_days",
        ok: true,
        warn: found.code != "days_in_monthly_pay",
        note: Some(format!(
            "{}:{}:{}:{}:{}",
            found.code, found.people, found.days, found.first, found.last
        )),
        blocking_refs: found.unsaid,
    }));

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
    crate::roster::lock_entity_month_in_tx(tx, run_id).await?;
    let saved = saved_lines(tx, run_id).await?;
    // The last write to the lines: from ATTENDANCE_CLOSED on nothing rewrites them.
    refresh_in_tx(tx, run_id).await?;
    let mut roster = crate::roster::live_lines_in_tx(tx, run_id).await?;
    for line in &mut roster {
        line.id = line.id.filter(|id| saved.contains(id));
    }
    // Recomputed HERE, inside the closing transaction, behind the run's
    // FOR UPDATE lock — never read back from a verdict computed earlier
    // (`close_receipt` is the attestation record this close writes, never an
    // input to it). A verdict trusted later is a TOCTOU hole.
    let preflight = preflight_for(tx, &run, &roster, &PendingSnapshots::default()).await?;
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
