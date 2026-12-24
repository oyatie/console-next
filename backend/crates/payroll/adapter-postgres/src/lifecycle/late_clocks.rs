// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a run asks about days clocked after their month was closed: nobody's pay holds them until a
//! person decides.
use console_attendance_application::overtime::LateClockRow;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::LifecycleError;

/// The run before run `$1` in its series.
macro_rules! previous_run {
    () => {
        "SELECT p.id FROM payroll_draft_runs r JOIN payroll_draft_runs p \
           ON p.org_id = r.org_id AND p.period_end < r.period_start \
          AND p.pay_group_id IS NOT DISTINCT FROM r.pay_group_id \
          AND p.kind IS NOT DISTINCT FROM r.kind \
          AND (r.pay_group_id IS NOT NULL OR p.source_label = r.source_label) \
         WHERE r.id = $1 ORDER BY p.period_end DESC, p.created_at DESC, p.id DESC LIMIT 1"
    };
}
pub(crate) use previous_run;

/// The first day the run asks about: the run before it may have paid while people still worked.
/// None for an exit settlement, which reads no attendance.
pub async fn since_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
) -> Result<Option<Date>, LifecycleError> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT COALESCE(p.variable_period_start, p.period_start, r.variable_period_start, r.period_start) \
         FROM payroll_draft_runs r LEFT JOIN payroll_draft_runs p ON p.id = (",
        previous_run!(),
        ") WHERE r.id = $1 AND r.kind IS DISTINCT FROM 'EXIT_SETTLEMENT'",
    ))
    .bind(run)
    .fetch_optional(tx.as_mut())
    .await?)
}

/// Asks once for each line about those of `rows` that no run paid from a record, and that no
/// question confirmed elsewhere or carried to this run names. Days that are recorded since leave
/// the question, which is asked again without them: an amount entered for them may now pay twice.
pub async fn sync_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    rows: &[LateClockRow],
) -> Result<(), LifecycleError> {
    sqlx::query(
        "WITH late AS MATERIALIZED (SELECT l.id, jsonb_agg(c.row - 'employee_id' ORDER BY c.row->>'work_date') AS days \
           FROM payroll_draft_lines l JOIN jsonb_array_elements($2) c(row) ON c.row->>'employee_id' = l.employee_id::text \
           CROSS JOIN LATERAL (SELECT (c.row->>'work_date')::date AS on_day) d \
           WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' \
             AND NOT EXISTS (SELECT 1 FROM payroll_draft_lines p JOIN payroll_draft_runs r ON r.org_id = p.org_id AND r.id = p.run_id \
               JOIN attendance_close_snapshot_days s ON s.org_id = p.org_id AND s.snapshot_id = ANY(p.attendance_snapshot_ids) \
                 AND s.employee_id = p.employee_id AND s.work_date = d.on_day \
               WHERE p.org_id = l.org_id AND p.employee_id = l.employee_id AND p.calculation_status <> 'VOID' AND r.status <> 'VOID' \
                 AND s.entry_kind IS NOT NULL AND d.on_day BETWEEN COALESCE(r.variable_period_start, r.period_start) \
                   AND COALESCE(r.variable_period_end, r.period_end)) \
             AND NOT EXISTS (SELECT 1 FROM payroll_run_exceptions e JOIN payroll_draft_runs r ON r.org_id = e.org_id AND r.id = e.run_id \
               WHERE e.org_id = l.org_id AND e.employee_id = l.employee_id AND r.status <> 'VOID' \
                 AND CASE WHEN r.id = $1 THEN e.line_id IS NULL ELSE e.status = 'CONFIRMED' END \
                 AND e.detail->'late_clock_days' @> jsonb_build_array(jsonb_build_object('work_date', c.row->'work_date'))) \
           GROUP BY l.id), \
         recorded AS (UPDATE payroll_run_exceptions e SET detail = e.detail || '{\"late_clock_days\": []}', status = 'OPEN', \
             resolved_at = NULL, resolved_by = NULL, resolved_reason = NULL, updated_at = now() \
           WHERE e.run_id = $1 AND e.line_id IS NOT NULL AND e.kind = 'RETRO_ADJUSTMENT' \
             AND e.detail->'late_clock_days' <> '[]' AND e.line_id NOT IN (SELECT id FROM late)) \
         INSERT INTO payroll_run_exceptions AS e \
           (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, summary_ko, detail, linked_refs) \
         SELECT l.org_id, l.run_id, l.id, l.employee_id, l.employee_display_name, 'RETRO_ADJUSTMENT', 'warn', 'late_clock_days', \
           jsonb_build_object('late_clock_days', late.days), \
           jsonb_build_array(jsonb_build_object('kind', 'employee', 'id', l.employee_id, 'code', l.employee_display_name)) \
         FROM late JOIN payroll_draft_lines l ON l.id = late.id \
         ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL DO UPDATE \
           SET detail = e.detail || excluded.detail, status = 'OPEN', resolved_at = NULL, resolved_by = NULL, resolved_reason = NULL, \
             updated_at = now() \
           WHERE e.detail->'late_clock_days' IS DISTINCT FROM excluded.detail->'late_clock_days'",
    )
    .bind(run)
    .bind(json!(rows))
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
