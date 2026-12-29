// SPDX-License-Identifier: LicenseRef-Proprietary
//! Closing an attendance month: the checks, the payroll lock of an organisation-wide close,
//! the close row, and the snapshot of what it froze, in one transaction.
use console_attendance_domain::close::MonthState;

use super::*;

impl PgAttendanceStore {
    /// The checks a month close runs, read without closing.
    pub async fn close_checks(
        &self,
        caller: &CallerScope,
        close: &CloseMonth,
    ) -> Result<ClosePreflightRead, AttendanceStoreError> {
        let branch_scope = close_branch(caller, close)?;
        let range = AttendanceDateRange::selected_month_with_buffer(&close.month)
            .map_err(app::AttendanceApplicationError::from)?;
        let caller_org = caller.org_id;
        let org = OrgId::from_uuid(caller_org);
        with_org_conn::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let last = month_after(range.from)? - Duration::days(1);
                let checks = close_checks(tx, caller_org, range.from, branch_scope).await?;
                // Read with their count: leave decided while the days are judged is in both.
                let undecided_leave = undecided_leave(tx, range.from, branch_scope).await?;
                let days = records::close_marks::close_days(
                    tx,
                    caller_org,
                    range.from,
                    last,
                    branch_scope,
                )
                .await
                .map_err(close_checks::unavailable)?;
                let checks = judged(tx, range.from, branch_scope, checks, days.counted).await?;
                Ok(ClosePreflightRead {
                    month: range.from,
                    branch_id: branch_scope,
                    checks: checks.read(),
                    can_close: checks.ready(),
                    before_start: days.before_start,
                    nothing_recorded: days.nothing,
                    undecided_leave,
                })
            })
        })
        .await
    }

    /// Whether the workplace's close alone holds the month, with no period lock over any day of
    /// it: only for a reader who may lock it.
    pub async fn no_period_lock(
        &self,
        org_id: Uuid,
        month: Date,
        branch: Uuid,
    ) -> Result<bool, AttendanceStoreError> {
        with_org_conn::<_, _, AttendanceStoreError>(
            &self.pool,
            OrgId::from_uuid(org_id),
            move |tx| {
                Box::pin(async move {
                    let state = schedule::Closes::shown(tx, month, true)
                        .await?
                        .state(month, &[Some(branch)]);
                    Ok(matches!(
                        state,
                        MonthState::Closed {
                            no_period_lock: true,
                            ..
                        }
                    ))
                })
            },
        )
        .await
    }

    pub async fn close_month(
        &self,
        caller: &CallerScope,
        close: CloseMonth,
    ) -> Result<MonthCloseRead, AttendanceStoreError> {
        if !close.attest {
            return Err(AttendanceStoreError::Application(
                app::AttendanceApplicationError::MissingAttestation,
            ));
        }
        let branch = close_branch(caller, &close)?;
        let month = AttendanceDateRange::selected_month_with_buffer(&close.month)
            .map_err(app::AttendanceApplicationError::from)?
            .from;
        let next = month_after(month)?;
        let last = next - Duration::days(1);
        let org = OrgId::from_uuid(caller.org_id);
        let caller = caller.clone();
        let id = Uuid::new_v4();
        with_audits::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| Box::pin(async move {
            close_month_lock(tx, caller.org_id, month).await?;
            // Every change that asks for the payroll period's key waits until the days are judged and stored.
            console_platform_db::lock_close_key(tx, caller.org_id).await?;
            let checks = close_checks(tx, caller.org_id, month, branch).await?;
            // The month's rule, read before this close exists: a new close has no snapshot yet.
            let rule = records::weekly_limit::FirstRuleMonths::load(tx).await?.rule(month);
            let row = records::snapshot::CloseRef { id, month, branch };
            let days = records::snapshot::evaluate(tx, caller.org_id, row, rule).await.map_err(close_checks::unavailable)?;
            let checks = judged(tx, month, branch, checks, days.counted.clone()).await?;
            if !checks.ready() {
                return Err(AttendanceStoreError::CloseBlocked(checks.read().into_iter().filter(|c| !c.ok).collect()));
            }
            let checks_json = json!({"open_exceptions": checks.open_exceptions, "pending_leave": checks.pending_leave, "already_closed": checks.already_closed, "blocking_marks": checks.blocking_marks, "before_start": checks.before_start, "undecided": checks.undecided});
            // A branch close is an attendance evidence snapshot only. It must
            // never acquire or create the organization-wide payroll period lock.
            // Organization-wide closes reuse or create that lock atomically.
            let (lock_id, created_period_lock) = if branch.is_some() {
                (None, false)
            } else {
                // Everyone who makes such a lock waits for the close's key first.
                let existing: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM period_locks WHERE domain='payroll' AND pay_group_id IS NULL AND unlocked_at IS NULL AND period_start = $1 AND period_end = $2 ORDER BY locked_at DESC LIMIT 1",
                ).bind(month).bind(last).fetch_optional(tx.as_mut()).await?;
                match existing {
                    Some(id) => (Some(id), false),
                    None => {
                        let overlaps: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM period_locks WHERE domain='payroll' AND pay_group_id IS NULL AND period_lock_effective(period_locks) AND period_start <= $2 AND period_end >= $1",
                        ).bind(month).bind(last).fetch_one(tx.as_mut()).await?;
                        if overlaps != 0 { return Err(AttendanceStoreError::Conflict); }
                        let id = sqlx::query_scalar(
                            "INSERT INTO period_locks (org_id,domain,period_start,period_end,reason,locked_by) VALUES ($1,'payroll',$2,$3,$4,$5) RETURNING id",
                        ).bind(caller.org_id).bind(month).bind(last).bind(format!("attendance close {}", close.month)).bind(caller.user_id).fetch_one(tx.as_mut()).await?;
                        (Some(id), true)
                    }
                }
            };
            let inserted = sqlx::query_as(
                "INSERT INTO attendance_month_closes (id,org_id,month,branch_id,checks,attested_by,period_lock_id) VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT (org_id,month,branch_id) DO NOTHING RETURNING attested_at,closed_at",
            ).bind(id).bind(caller.org_id).bind(month).bind(branch).bind(&checks_json).bind(caller.user_id).bind(lock_id).fetch_optional(tx.as_mut()).await?;
            let (attested_at, closed_at) = inserted.ok_or(AttendanceStoreError::Conflict)?;
            records::snapshot::store(tx, caller.org_id, vec![(row, rule, days)], caller.user_id, false).await?;
            close_self_approval::record_if_self_prepared(tx, org, caller.user_id, id, month, next, branch).await;
            if branch.is_none() {
                // Clock-ins do not wait for the close's key. Where the new lock refuses them, they read it under this one:
                // whoever did not see it commits before it, and the others wait from here on, so this comes last.
                console_platform_db::lock_period_lock_key(
                    tx,
                    console_platform_db::PeriodLockDomain::Payroll,
                    caller.org_id,
                )
                .await?;
            }
            let view = MonthCloseRead { id, month, branch_id: branch, checks: checks.read(), attested_by: caller.user_id, attested_at, period_lock_id: lock_id, closed_at, amendments: Vec::new() };
            let mut audits = vec![event(&caller,"attendance.close.confirm","attendance_month_close",id,branch,Some(json!({"periodLockId":lock_id})))?];
            if let Some(audit) = created_period_lock_audit(
                &caller,
                created_period_lock,
                lock_id,
                month,
                last,
            )? {
                audits.push(audit);
            }
            Ok((view, audits))
        })).await
    }
}
