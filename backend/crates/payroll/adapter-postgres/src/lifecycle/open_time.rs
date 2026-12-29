// SPDX-License-Identifier: LicenseRef-Proprietary
//! Overtime and holiday work that attendance was closed with before anybody approved it.
use super::*;

/// Its minutes by day on line `l` of run `r`, for a lateral join. Of a day two closes hold, the newer
/// counts. The first fence hands the period over as plain dates: under row security the index takes no
/// COALESCE, and every day the person ever had was read. The second has the few days with such time
/// found before the search for a newer close.
macro_rules! open_days {
    () => {
        "(SELECT COALESCE(jsonb_object_agg(d.work_date, d.excess_open_minutes), '{}') AS days \
          FROM (SELECT COALESCE(r.variable_period_start, r.period_start) AS first, \
                       COALESCE(r.variable_period_end, r.period_end) AS last OFFSET 0) p \
          CROSS JOIN LATERAL (SELECT d.* FROM attendance_close_snapshot_days d \
            WHERE d.org_id = l.org_id AND d.employee_id = l.employee_id AND d.snapshot_id = ANY(l.attendance_snapshot_ids) \
              AND d.work_date BETWEEN p.first AND p.last AND d.excess_open_minutes > 0 OFFSET 0) d \
          WHERE NOT EXISTS (SELECT 1 FROM attendance_close_snapshot_days n \
            JOIN attendance_close_snapshots o ON o.org_id = n.org_id AND o.id = n.snapshot_id \
            JOIN attendance_close_snapshots t ON t.org_id = d.org_id AND t.id = d.snapshot_id \
            WHERE n.org_id = d.org_id AND n.employee_id = d.employee_id AND n.snapshot_id = ANY(l.attendance_snapshot_ids) \
              AND n.work_date = d.work_date AND o.taken_at > t.taken_at))"
    };
}
pub(crate) use open_days;

/// Whether a day of `$now` has more of it than the question with the detail `$asked` names. The
/// month's sum would hide a day that came for another.
macro_rules! more_open {
    ($now:literal, $asked:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM jsonb_each_text(",
            $now,
            ") day WHERE day.value::bigint > COALESCE((",
            $asked,
            "->'overtime_open_days'->>day.key)::bigint, 0))"
        )
    };
}
pub(crate) use more_open;

/// Whether a line has more of it on a day than its question names: the run was calculated by the
/// release before, which did not ask. Both are read once and added up by line and day: joined, all of
/// the run's questions were read again for each line where the statistics did not know the run.
pub(crate) async fn unasked_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM ( \
           SELECT l.id, day.key, day.value::bigint AS open, 0 AS asked FROM payroll_draft_lines l \
             JOIN payroll_draft_runs r ON r.id = l.run_id AND r.org_id = l.org_id CROSS JOIN LATERAL ",
        open_days!(),
        " o CROSS JOIN LATERAL jsonb_each_text(o.days) day \
             WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' \
           UNION ALL \
           SELECT x.line_id, day.key, 0, day.value::bigint FROM payroll_run_exceptions x \
             CROSS JOIN LATERAL jsonb_each_text(NULLIF(x.detail->'overtime_open_days', 'null')) day \
             WHERE x.run_id = $1 AND x.line_id IS NOT NULL AND x.kind = 'OVERTIME_ALLOWANCE') days \
         GROUP BY id, key HAVING sum(open) > sum(asked))",
    ))
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await
}

/// Refuses to submit or approve a run that did not ask about all of it.
pub(crate) async fn refuse_unasked_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), LifecycleError> {
    if !unasked_in_tx(tx, run_id).await? {
        return Ok(());
    }
    Err(LifecycleError::Refused(
        console_kernel_core::KernelError::conflict(
            "attendance was closed with overtime or holiday work that nobody approved and the run did not ask about; calculate the run again",
        )
        .with_code("open_time_not_asked"),
    ))
}
