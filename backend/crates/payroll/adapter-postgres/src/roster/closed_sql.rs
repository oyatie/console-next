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

/// Whether snapshot `$s` is no longer current: replaced by a later generation, or its month
/// reopened since it was taken.
macro_rules! snapshot_changed {
    ($s:literal) => {
        concat!(
            "(",
            $s,
            ".superseded_at IS NOT NULL OR EXISTS (SELECT 1 FROM period_locks pl \
             WHERE pl.org_id = ",
            $s,
            ".org_id AND pl.domain = 'payroll' AND pl.pay_group_id IS NULL \
               AND pl.period_start <= (",
            $s,
            ".month + interval '1 month' - interval '1 day')::date \
               AND pl.period_end >= ",
            $s,
            ".month AND pl.unlocked_at > ",
            $s,
            ".taken_at))"
        )
    };
}

/// A closed line's snapshot `s` that has changed since the line read it. `$1` is the run.
macro_rules! stale_closed_lines {
    () => {
        concat!(
            "SELECT l.id FROM payroll_draft_lines l \
             CROSS JOIN LATERAL unnest(l.attendance_snapshot_ids) sid \
             JOIN attendance_close_snapshots s ON s.org_id = l.org_id AND s.id = sid \
             WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' AND l.time_source = 'CLOSED_ATTENDANCE' \
               AND ",
            snapshot_changed!("s")
        )
    };
}

/// Whether some line of the run reads closed attendance that has changed since.
pub(in crate::roster) const ATTENDANCE_CHANGED_SQL: &str =
    concat!("SELECT EXISTS (", stale_closed_lines!(), ")");

/// The run's lines that read closed attendance that has changed since.
pub(in crate::roster) const CHANGED_LINES_SQL: &str = concat!(
    "SELECT DISTINCT id FROM (",
    stale_closed_lines!(),
    ") changed"
);

/// Whether a line reads a close that has no current snapshot again: its month is open.
pub(in crate::roster) const MONTH_OPEN_SQL: &str = concat!(
    "SELECT EXISTS (",
    stale_closed_lines!(),
    " AND NOT EXISTS (SELECT 1 FROM attendance_close_snapshots n \
       WHERE n.org_id = s.org_id AND n.close_id = s.close_id AND NOT ",
    snapshot_changed!("n"),
    "))"
);

/// Of the changed lines `$1`, those of someone no longer on the run's roster: not employed in
/// its pay period, or with no assignment over it (in the pay group's legal entity, for a group
/// run), even where the new close still holds them. The line leaves the run as the roster
/// retracts a leaver. Someone still on the roster stays, even with no day to work in an arrears
/// attendance period. Returns the lines it takes out.
pub(in crate::roster) const RETRACT_LEAVERS_SQL: &str = concat!(
    "UPDATE payroll_draft_lines x SET calculation_status = 'VOID', blockers = '[]'::jsonb, updated_at = now() \
     FROM payroll_draft_runs r \
     WHERE r.org_id = x.org_id AND r.id = x.run_id AND x.id = ANY($1) AND x.calculation_status <> 'VOID' \
       AND NOT EXISTS (SELECT 1 FROM employees e JOIN employment_assignments a \
         ON a.org_id = e.org_id AND a.employee_id = e.id AND a.superseded_at IS NULL \
        AND a.valid_from <= r.period_end AND (a.valid_to IS NULL OR a.valid_to > r.period_start) \
        AND (r.pay_group_id IS NULL OR a.legal_entity_id = (SELECT g.legal_entity_id FROM pay_groups g \
             WHERE g.org_id = r.org_id AND g.id = r.pay_group_id)) \
       WHERE e.org_id = x.org_id AND e.id = x.employee_id \
         AND e.merged_into_employee_id IS NULL AND e.employment_status <> 'VOIDED' \
         AND NOT (e.employment_status = 'EXITED' AND e.exit_on IS NULL) \
         AND (e.hire_on IS NULL OR e.hire_on <= r.period_end) \
         AND (e.exit_on IS NULL OR e.exit_on >= r.period_start)) \
     RETURNING x.id"
);

/// A changed line of someone on the roster who is not employed on any day of the attendance
/// period, which the new close so holds for no day: their attendance time is none, read from
/// the same closes, now current, so the line stays tracked. `$1` is the run.
pub(in crate::roster) const NO_ATTENDANCE_DAYS_SQL: &str = concat!(
    "UPDATE payroll_draft_lines x SET work_days = 0, work_days_exact = 0, regular_hours = 0, \
       regular_minutes = 0, overtime_hours = 0, overtime_minutes = 0, night_hours = 0, night_minutes = 0, \
       holiday_hours = 0, holiday_minutes = 0, holiday_overtime_minutes = 0, updated_at = now(), \
       attendance_snapshot_ids = ARRAY(SELECT DISTINCT n.id FROM unnest(x.attendance_snapshot_ids) sid \
         JOIN attendance_close_snapshots s ON s.org_id = x.org_id AND s.id = sid \
         JOIN attendance_close_snapshots n ON n.org_id = s.org_id AND n.close_id = s.close_id \
         WHERE NOT ",
    snapshot_changed!("n"),
    " ORDER BY n.id) \
     FROM payroll_draft_runs r, employees e \
     WHERE r.org_id = x.org_id AND r.id = x.run_id AND e.org_id = x.org_id AND e.id = x.employee_id \
       AND x.id IN (",
    stale_closed_lines!(),
    ") AND GREATEST(COALESCE(r.variable_period_start, r.period_start), COALESCE(e.hire_on, r.period_start)) \
         > LEAST(COALESCE(r.variable_period_end, r.period_end), COALESCE(e.exit_on, r.period_end))"
);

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
