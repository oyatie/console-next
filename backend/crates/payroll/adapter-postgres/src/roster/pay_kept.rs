// SPDX-License-Identifier: LicenseRef-Proprietary
//! Attendance that was corrected after somebody's pay was entered. Entered pay stays as it is, so the run says whose
//! recognised time is another one than it was entered for.

/// Asks about each such line of run `$1`, by what changed, and once for the same time. The pay is compared with the
/// calculations before, without back pay: the first of those that share it is the one it was entered for, and the
/// closes in force then still hold that time: a run stores pay only with its calculation, in one request. So neither a
/// first calculation asks nor one after another pay was entered, while a file that states the same pay again does not
/// answer.
///
/// Whoever is paid by the month is asked about for a day less or more, worked or on annual leave, and for overtime,
/// night and holiday work, but not for hours within a day. Where nothing says what somebody is paid by, hours count.
/// Returns how many it adds or opens again.
///
/// The first fence hands the period over as plain dates, as `open_days` does. The second keeps the days of whoever has no
/// newer close unread, which on a first calculation is everybody.
///
/// `ACCOUNT_VERIFICATION` is the one kind that no other question of a line has; `hours_changed` tells what it is about.
pub(in crate::roster) const ASK_ABOUT_KEPT_PAY_SQL: &str = concat!(
    "WITH changed AS MATERIALIZED ( \
       SELECT l.org_id, l.run_id, l.id, l.employee_id, l.employee_display_name, \
              jsonb_build_object('hours_changed', differs.time, 'entered_won', c.gross_won - c.retro_adjustment_won) AS detail \
       FROM (SELECT org_id, id, COALESCE(variable_period_start, period_start) AS first, COALESCE(variable_period_end, period_end) AS last \
             FROM payroll_draft_runs WHERE id = $1 OFFSET 0) r \
       JOIN payroll_draft_lines l ON l.org_id = r.org_id AND l.run_id = r.id AND l.time_source = 'CLOSED_ATTENDANCE' \
       JOIN ",
    calculation_in_force!("$1"),
    " CROSS JOIN LATERAL ( \
           SELECT min(v.created_at) AS at FROM payroll_line_calculations v \
           WHERE v.org_id = l.org_id AND v.line_id = l.id AND v.version > COALESCE(( \
               SELECT max(o.version) FROM payroll_line_calculations o WHERE o.org_id = l.org_id AND o.line_id = l.id \
                 AND o.gross_won - o.retro_adjustment_won <> c.gross_won - c.retro_adjustment_won), 0)) since \
       CROSS JOIN LATERAL (SELECT since.at WHERE EXISTS (SELECT 1 FROM attendance_close_snapshots n \
           WHERE n.org_id = l.org_id AND n.id = ANY(l.attendance_snapshot_ids) AND n.taken_at > since.at) OFFSET 0) entered \
       CROSS JOIN LATERAL ( \
           SELECT jsonb_agg(jsonb_build_object('of', q.of, 'from', q.was, 'to', q.now) ORDER BY q.nr) AS time FROM ( \
               SELECT q.nr, q.of, COALESCE(sum(q.amount) FILTER (WHERE d.entered), 0) AS was, \
                      COALESCE(sum(q.amount) FILTER (WHERE NOT d.entered), 0) AS now \
               FROM (SELECT DISTINCT ON (side.entered, d.work_date) side.entered, d.* \
                     FROM (VALUES (true), (false)) side(entered) \
                     JOIN attendance_close_snapshots s ON s.org_id = l.org_id AND CASE WHEN side.entered \
                       THEN s.taken_at <= entered.at AND (s.superseded_at IS NULL OR s.superseded_at > entered.at) \
                       ELSE s.id = ANY(l.attendance_snapshot_ids) END \
                     JOIN attendance_close_snapshot_days d ON d.org_id = s.org_id AND d.snapshot_id = s.id \
                      AND d.employee_id = l.employee_id AND d.work_date BETWEEN r.first AND r.last \
                     ORDER BY side.entered, d.work_date, s.taken_at DESC, s.id) d \
               CROSS JOIN LATERAL (SELECT d.plain + d.night AS regular, d.overtime + d.overtime_night AS overtime, \
                   d.holiday + d.holiday_night + d.holiday_overtime + d.holiday_overtime_night AS holiday) sums \
               CROSS JOIN LATERAL (VALUES \
                   (1, 'DAYS', (sums.regular + sums.overtime + sums.holiday > 0 OR d.off_work IS NOT DISTINCT FROM 'ANNUAL_LEAVE')::int), \
                   (2, 'REGULAR', sums.regular), (3, 'OVERTIME', sums.overtime), \
                   (4, 'NIGHT', d.night + d.overtime_night + d.holiday_night + d.holiday_overtime_night), \
                   (5, 'HOLIDAY', sums.holiday)) q(nr, of, amount) \
               GROUP BY q.nr, q.of) q \
           WHERE q.was <> q.now AND (q.of <> 'REGULAR' OR COALESCE((SELECT ",
    console_platform_db::wage_unit_on!("d.org_id", "d.employee_id", "d.work_date"),
    " FROM (SELECT l.org_id, l.employee_id, LEAST(r.last, e.exit_on) AS work_date FROM employees e \
                     WHERE e.org_id = l.org_id AND e.id = l.employee_id) d) NOT IN ('MONTHLY', 'ANNUAL'), true))) differs \
       WHERE differs.time IS NOT NULL \
     ), answered AS ( \
       UPDATE payroll_run_exceptions x SET detail = x.detail || '{\"unlisted_days\": []}', updated_at = now() \
       WHERE x.run_id = $1 AND x.line_id IS NOT NULL AND x.detail ? 'hours_changed' AND NOT x.detail ? 'unlisted_days' \
         AND NOT EXISTS (SELECT 1 FROM changed n WHERE n.id = x.line_id) \
     ) \
     INSERT INTO payroll_run_exceptions AS x \
       (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, summary_ko, detail) \
     SELECT org_id, run_id, id, employee_id, employee_display_name, 'ACCOUNT_VERIFICATION', 'warn', 'hours_changed', detail \
     FROM changed \
     ON CONFLICT (org_id, run_id, line_id, kind) WHERE line_id IS NOT NULL \
     DO UPDATE SET detail = excluded.detail, status = 'OPEN', resolved_at = NULL, resolved_by = NULL, resolved_reason = NULL, \
       updated_at = now() \
     WHERE x.detail IS DISTINCT FROM excluded.detail"
);
