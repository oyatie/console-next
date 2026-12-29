// SPDX-License-Identifier: LicenseRef-Proprietary
//! Overtime and holiday work that attendance was closed with before anybody approved it.
use super::*;

/// Its minutes by day on line `l` of run `r`, for a lateral join.
macro_rules! open_days {
    () => {
        "(SELECT COALESCE(jsonb_object_agg(days.work_date, days.minutes), '{}') AS days FROM ( \
            SELECT DISTINCT ON (d.work_date) d.work_date, d.excess_open_minutes AS minutes FROM attendance_close_snapshot_days d \
            JOIN attendance_close_snapshots s ON s.org_id = d.org_id AND s.id = d.snapshot_id \
            WHERE d.org_id = l.org_id AND d.employee_id = l.employee_id AND d.snapshot_id = ANY(l.attendance_snapshot_ids) \
              AND d.work_date BETWEEN COALESCE(r.variable_period_start, r.period_start) AND COALESCE(r.variable_period_end, r.period_end) \
            ORDER BY d.work_date, s.taken_at DESC, s.id) days WHERE days.minutes > 0)"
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

/// Whether a line has more of it than its question names: the run was calculated by the release
/// before, which did not ask.
pub(crate) async fn unasked_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM payroll_draft_lines l \
           JOIN payroll_draft_runs r ON r.id = l.run_id AND r.org_id = l.org_id CROSS JOIN LATERAL ",
        open_days!(),
        " open LEFT JOIN payroll_run_exceptions x \
             ON x.run_id = l.run_id AND x.line_id = l.id AND x.kind = 'OVERTIME_ALLOWANCE' \
           WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' AND ",
        more_open!("open.days", "x.detail"),
        ")",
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
