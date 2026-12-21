// SPDX-License-Identifier: LicenseRef-Proprietary
//! The closed attendance a roster line takes its time from.

/// `closed_days` and `closed`, as `WITH` items that follow `employee_metrics` in
/// [`super::MATERIALISE_ROSTER_SQL`]; `$1` is the org and `$2` the run.
macro_rules! closed_attendance_ctes {
    () => {
        r#"), closed_days AS (
    -- Closed attendance in the run's attendance period, one row per person-day: the newest
    -- current snapshot holding it, when a workplace close and the company's close both do.
    SELECT DISTINCT ON (sd.employee_id, sd.work_date) sd.*
    FROM attendance_close_snapshot_days sd
    JOIN attendance_close_snapshots cs ON cs.org_id = sd.org_id AND cs.id = sd.snapshot_id
    JOIN payroll_draft_runs pr ON pr.org_id = sd.org_id AND pr.id = $2
    WHERE sd.org_id = $1 AND cs.superseded_at IS NULL
      AND sd.work_date BETWEEN COALESCE(pr.variable_period_start, pr.period_start)
                           AND COALESCE(pr.variable_period_end, pr.period_end)
    ORDER BY sd.employee_id, sd.work_date, cs.taken_at DESC
), closed AS (
    -- A person's closed time, used only when current snapshots hold every day of the
    -- attendance period within their employment: the coverage the close accepts. Partly
    -- closed attendance leaves the line to its imported cells.
    SELECT cd.employee_id,
           sum(plain + night)::bigint AS regular_minutes,
           sum(overtime + overtime_night)::bigint AS overtime_minutes,
           sum(night + overtime_night + holiday_night + holiday_overtime_night)::bigint AS night_minutes,
           sum(holiday + holiday_night + holiday_overtime + holiday_overtime_night)::bigint AS holiday_minutes,
           sum(holiday_overtime + holiday_overtime_night)::bigint AS holiday_overtime_minutes,
           count(*) FILTER (WHERE plain + night + overtime + overtime_night + holiday + holiday_night
                                  + holiday_overtime + holiday_overtime_night > 0) AS work_days,
           array_agg(DISTINCT snapshot_id) AS snapshot_ids
    FROM closed_days cd
    JOIN payroll_draft_runs pr ON pr.org_id = cd.org_id AND pr.id = $2
    JOIN employees e ON e.org_id = cd.org_id AND e.id = cd.employee_id
    GROUP BY cd.employee_id, pr.period_start, pr.period_end, pr.variable_period_start,
             pr.variable_period_end, e.hire_on, e.exit_on
    HAVING count(*) FILTER (WHERE cd.work_date BETWEEN
               GREATEST(COALESCE(pr.variable_period_start, pr.period_start), COALESCE(e.hire_on, pr.period_start))
               AND LEAST(COALESCE(pr.variable_period_end, pr.period_end), COALESCE(e.exit_on, pr.period_end)))
         >= LEAST(COALESCE(pr.variable_period_end, pr.period_end), COALESCE(e.exit_on, pr.period_end))
          - GREATEST(COALESCE(pr.variable_period_start, pr.period_start), COALESCE(e.hire_on, pr.period_start)) + 1
"#
    };
}
