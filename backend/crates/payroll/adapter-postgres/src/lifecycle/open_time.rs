// SPDX-License-Identifier: LicenseRef-Proprietary
//! Overtime and holiday work that attendance was closed with before anybody approved it.
use super::*;

/// Its minutes on line `l` of run `r`, for a lateral join.
macro_rules! open_minutes {
    () => {
        "(SELECT COALESCE(sum(excess_open_minutes), 0)::bigint AS minutes FROM ( \
            SELECT DISTINCT ON (d.work_date) d.excess_open_minutes FROM attendance_close_snapshot_days d \
            JOIN attendance_close_snapshots s ON s.org_id = d.org_id AND s.id = d.snapshot_id \
            WHERE d.org_id = l.org_id AND d.employee_id = l.employee_id AND d.snapshot_id = ANY(l.attendance_snapshot_ids) \
              AND d.work_date BETWEEN COALESCE(r.variable_period_start, r.period_start) AND COALESCE(r.variable_period_end, r.period_end) \
            ORDER BY d.work_date, s.taken_at DESC, s.id) days)"
    };
}
pub(crate) use open_minutes;

/// Refuses while a line has more of it than its question names: the run was calculated by the
/// release before, which did not ask.
pub(super) async fn refuse_unasked_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<(), LifecycleError> {
    let unasked: bool = sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM payroll_draft_lines l \
           JOIN payroll_draft_runs r ON r.id = l.run_id AND r.org_id = l.org_id CROSS JOIN LATERAL ",
        open_minutes!(),
        " open LEFT JOIN payroll_run_exceptions x \
             ON x.run_id = l.run_id AND x.line_id = l.id AND x.kind = 'OVERTIME_ALLOWANCE' \
           WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' \
             AND open.minutes > COALESCE((x.detail->>'overtime_open_minutes')::bigint, 0))",
    ))
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if !unasked {
        return Ok(());
    }
    Err(LifecycleError::Refused(
        console_kernel_core::KernelError::conflict(
            "attendance was closed with overtime or holiday work that nobody approved and the run did not ask about; calculate the run again",
        )
        .with_code("open_time_not_asked"),
    ))
}
