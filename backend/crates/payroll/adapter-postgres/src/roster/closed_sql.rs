// SPDX-License-Identifier: LicenseRef-Proprietary
//! The closed attendance a roster line takes its time from.

/// `closed_days` and `closed`, as `WITH` items that follow `employee_metrics` in
/// [`super::sql::MATERIALISE_ROSTER_SQL`]; `$1` is the org and `$2` the run.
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

/// A snapshot a closed line read that is no longer current: replaced by a later generation, or
/// its month reopened since it was taken. `$1` is the run.
macro_rules! stale_closed_lines {
    () => {
        "SELECT l.id FROM payroll_draft_lines l \
         CROSS JOIN LATERAL unnest(l.attendance_snapshot_ids) sid \
         JOIN attendance_close_snapshots s ON s.org_id = l.org_id AND s.id = sid \
         WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' AND l.time_source = 'CLOSED_ATTENDANCE' \
           AND (s.superseded_at IS NOT NULL OR EXISTS (SELECT 1 FROM period_locks pl \
             WHERE pl.org_id = s.org_id AND pl.domain = 'payroll' AND pl.pay_group_id IS NULL \
               AND pl.period_start <= (s.month + interval '1 month' - interval '1 day')::date \
               AND pl.period_end >= s.month AND pl.unlocked_at > s.taken_at))"
    };
}

/// Whether some line of the run reads closed attendance that has changed since.
pub(in crate::roster) const ATTENDANCE_CHANGED_SQL: &str =
    concat!("SELECT EXISTS (", stale_closed_lines!(), ")");

/// Rewrites the time of a run's stale closed-attendance lines from the current snapshots,
/// where those hold the line's whole attendance period; `$1` is the org and `$2` the run.
pub(in crate::roster) const REFRESH_CLOSED_TIME_SQL: &str = concat!(
    "WITH stale AS (",
    "SELECT l.id FROM payroll_draft_lines l CROSS JOIN LATERAL unnest(l.attendance_snapshot_ids) sid \
     JOIN attendance_close_snapshots s ON s.org_id = l.org_id AND s.id = sid \
     WHERE l.org_id = $1 AND l.run_id = $2 AND l.calculation_status <> 'VOID' \
       AND l.time_source = 'CLOSED_ATTENDANCE' AND s.superseded_at IS NOT NULL",
    closed_attendance_ctes!(),
    ") UPDATE payroll_draft_lines l SET work_days = c.work_days, work_days_exact = c.work_days, \
       regular_hours = c.regular_minutes / 60.0, regular_minutes = c.regular_minutes, \
       overtime_hours = c.overtime_minutes / 60.0, overtime_minutes = c.overtime_minutes, \
       night_hours = c.night_minutes / 60.0, night_minutes = c.night_minutes, \
       holiday_hours = c.holiday_minutes / 60.0, holiday_minutes = c.holiday_minutes, \
       holiday_overtime_minutes = c.holiday_overtime_minutes, attendance_snapshot_ids = c.snapshot_ids, \
       updated_at = now() \
     FROM closed c WHERE l.id IN (SELECT id FROM stale) AND l.employee_id = c.employee_id"
);
