// SPDX-License-Identifier: LicenseRef-Proprietary
//! The closed attendance a roster line takes its time from.

/// The run's attendance period as a `WITH` item's query, with the current snapshots of its months, the newest
/// first; `$1` is the org and `$2` the run. A snapshot holds days of its own month only.
macro_rules! attendance_period {
    () => {
        "SELECT r.*, ARRAY(SELECT s.id FROM attendance_close_snapshots s \
                           WHERE s.org_id = $1 AND s.superseded_at IS NULL AND s.month BETWEEN r.first - 30 AND r.last \
                           ORDER BY s.taken_at DESC, s.id) AS kept \
         FROM (SELECT COALESCE(variable_period_start, period_start) AS first, \
                      COALESCE(variable_period_end, period_end) AS last \
               FROM payroll_draft_runs WHERE org_id = $1 AND id = $2) r"
    };
}

/// The roster's last `WITH` items, after `roster_ctes!`: the people `listed`, and the attendance `period`.
macro_rules! listed_ctes {
    () => {
        concat!(
            r#"), listed AS MATERIALIZED (
    SELECT em.*
    FROM employee_metrics em
    CROSS JOIN scope s
    WHERE CASE WHEN s.pay_group_id IS NULL
               THEN em.payroll_source_row_count > 0 OR em.attendance_source_row_count > 0
               ELSE em.employee_id IN (SELECT employee_id FROM members) END
), period AS MATERIALIZED ("#,
            attendance_period!()
        )
    };
}

/// The first day attendance can hold of employee `e` from `$from` on: nobody is on a timesheet before
/// they are hired, nor before their first placement. GREATEST leaves out a day that is NULL. Where
/// `$bare` is false, the line has imported attendance, which may pay the days before the placement:
/// closed attendance takes its place only when it holds them too.
macro_rules! held_from {
    ($from:literal) => {
        held_from!($from, "TRUE")
    };
    ($from:literal, $bare:literal) => {
        concat!(
            "GREATEST(",
            $from,
            ", e.hire_on, CASE WHEN ",
            $bare,
            " THEN (SELECT min(a.valid_from) FROM employment_assignments a \
             WHERE a.org_id = e.org_id AND a.employee_id = e.id AND a.superseded_at IS NULL) END)"
        )
    };
}

pub(crate) use held_from;

/// The closed time of `$employee` in the attendance period `p`, as a lateral subquery's query: no row, or the
/// one that holds it; `$1` is the org, `$bare` whether the line has no imported attendance. It is
/// read person by person, by person and date: joined as one set, the whole company's days were read
/// again for each line where the statistics expected one line.
///
/// Of each day it takes the newest current snapshot holding it, when a workplace close and the
/// company's close both do. The time is used only when current snapshots hold every day of the
/// attendance period from [`held_from`] on, up to an exit date: the coverage the close accepts.
/// Partly closed attendance leaves the line to its imported cells.
macro_rules! closed_time {
    ($employee:literal, $bare:literal) => {
        concat!(r#"
    SELECT e.id AS employee_id,
           sum(plain + night)::bigint AS regular_minutes,
           sum(overtime + overtime_night)::bigint AS overtime_minutes,
           sum(night + overtime_night + holiday_night + holiday_overtime_night)::bigint AS night_minutes,
           sum(holiday + holiday_night + holiday_overtime + holiday_overtime_night)::bigint AS holiday_minutes,
           sum(holiday_overtime + holiday_overtime_night)::bigint AS holiday_overtime_minutes,
           count(*) FILTER (WHERE plain + night + overtime + overtime_night + holiday + holiday_night
                                  + holiday_overtime + holiday_overtime_night > 0) AS work_days,
           array_agg(DISTINCT snapshot_id) AS snapshot_ids
    FROM employees e
    CROSS JOIN LATERAL (SELECT "#, held_from!("p.first", $bare), r#" AS first OFFSET 0) own
    CROSS JOIN LATERAL (
        SELECT DISTINCT ON (sd.work_date) sd.*
        FROM attendance_close_snapshot_days sd
        WHERE sd.org_id = $1 AND sd.employee_id = e.id
          AND sd.work_date BETWEEN p.first AND p.last AND sd.snapshot_id = ANY(p.kept)
        ORDER BY sd.work_date, array_position(p.kept, sd.snapshot_id)
    ) cd
    WHERE e.org_id = $1 AND e.id = "#, $employee, r#"
    GROUP BY e.id
    HAVING count(*) FILTER (WHERE cd.work_date BETWEEN own.first AND LEAST(p.last, e.exit_on))
         >= LEAST(p.last, e.exit_on) - min(own.first) + 1
"#)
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

/// The lines of run `$1` that read closed attendance changed since, of its snapshots `s` those
/// that `$more` holds for too. The changed snapshots are found once for the run: looked up for each
/// line, every line went through the locks of all the months closed so far.
macro_rules! stale_closed_lines {
    ($more:expr) => {
        concat!(
            "SELECT l.id FROM payroll_draft_lines l \
             WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' AND l.time_source = 'CLOSED_ATTENDANCE' \
               AND l.attendance_snapshot_ids && ARRAY( \
                 SELECT s.id FROM payroll_draft_runs r JOIN attendance_close_snapshots s ON s.org_id = r.org_id \
                 WHERE r.id = $1 AND ",
            snapshot_changed!("s"),
            $more,
            ")"
        )
    };
}

/// The run's lines whose time a close must give again: those that read closed attendance changed
/// since, and those a calculation left waiting for a close that holds them. `$1` is the run.
macro_rules! changed_lines {
    () => {
        concat!(
            stale_closed_lines!(""),
            " UNION ALL SELECT w.id FROM payroll_draft_lines w WHERE w.run_id = $1 \
               AND w.calculation_status <> 'VOID' AND w.blockers ? 'ATTENDANCE_NOT_CLOSED' \
               AND (w.time_source = 'CLOSED_ATTENDANCE' OR w.attendance_source_row_count + w.attendance_event_count = 0)"
        )
    };
}

/// Whether the person of line `x` is on the roster of its run `r`: employed in its pay period
/// and assigned over it (in the pay group's legal entity, for a group run).
macro_rules! on_roster {
    () => {
        "EXISTS (SELECT 1 FROM employees e JOIN employment_assignments a \
         ON a.org_id = e.org_id AND a.employee_id = e.id AND a.superseded_at IS NULL \
        AND a.valid_from <= r.period_end AND (a.valid_to IS NULL OR a.valid_to > r.period_start) \
        AND (r.pay_group_id IS NULL OR a.legal_entity_id = (SELECT g.legal_entity_id FROM pay_groups g \
             WHERE g.org_id = r.org_id AND g.id = r.pay_group_id)) \
       WHERE e.org_id = x.org_id AND e.id = x.employee_id \
         AND e.merged_into_employee_id IS NULL AND e.employment_status <> 'VOIDED' \
         AND NOT (e.employment_status = 'EXITED' AND e.exit_on IS NULL) \
         AND (e.hire_on IS NULL OR e.hire_on <= r.period_end) \
         AND (e.exit_on IS NULL OR e.exit_on >= r.period_start))"
    };
}

/// Whether `$employee`, whose last day was in `$start`..`$end`, has a settlement `f` of the
/// remaining wages of their current employment, by the same legal entity, that satisfies
/// `$state`; `t` is its statement and `c` its exit case. Severance is no wage.
macro_rules! final_pay {
    ($org:literal, $employee:literal, $entity:literal, $start:literal, $end:literal, $state:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM payroll_draft_runs f \
               JOIN payroll_draft_lines fl ON fl.org_id = f.org_id AND fl.run_id = f.id \
               JOIN employees fe ON fe.org_id = fl.org_id AND fe.id = fl.employee_id \
               JOIN pay_groups fg ON fg.org_id = f.org_id AND fg.id = f.pay_group_id \
               LEFT JOIN payroll_exit_payment_statements t ON t.org_id = f.org_id AND t.run_id = f.id \
               LEFT JOIN employee_exit_cases c ON c.org_id = t.org_id AND c.id = t.case_id \
               WHERE f.org_id = ", $org, " AND f.kind = 'EXIT_SETTLEMENT' \
                 AND fl.employee_id = ", $employee, " AND fl.calculation_status <> 'VOID' \
                 AND f.period_end BETWEEN ", $start, " AND ", $end, " \
                 AND (fe.hire_on IS NULL OR fe.hire_on <= f.period_end) \
                 AND (fg.legal_entity_id = ", $entity, ") IS NOT FALSE \
                 AND t.component IS DISTINCT FROM 'SEVERANCE_PAY' AND ", $state, ")"
        )
    };
}

/// Whether such a settlement pays, or has paid, them. One whose exit was withdrawn never
/// reaches the bank.
macro_rules! final_pay_settled {
    ($org:literal, $employee:literal, $entity:literal, $start:literal, $end:literal) => {
        final_pay!(
            $org, $employee, $entity, $start, $end,
            "f.status NOT IN ('VOID', 'REJECTED') \
             AND (c.status IS NULL OR c.status NOT IN ('REJECTED', 'CANCELLED') \
                  OR EXISTS (SELECT 1 FROM payroll_disbursements d WHERE d.org_id = f.org_id \
                             AND d.run_id = f.id AND d.status IN ('SUBMITTED_TO_BANK', 'PAID')))"
        )
    };
}

/// The run's lines `x` a changed close or a settlement took out, by the reason recorded on them, whose person is
/// on the roster of run `r` again, in the pay group the roster pays them in, has no other line on
/// it, and is owed no replacement of a rejected settlement. `$1` is the run.
macro_rules! returned_lines {
    () => {
        concat!(
            "SELECT x.id FROM payroll_draft_lines x \
             JOIN payroll_draft_runs r ON r.org_id = x.org_id AND r.id = x.run_id \
             WHERE x.run_id = $1 AND x.calculation_status = 'VOID' \
               AND x.blockers ? 'LEFT_ROSTER_AFTER_CLOSE' AND ",
            on_roster!(),
            " AND NOT EXISTS (SELECT 1 FROM payroll_draft_lines o WHERE o.org_id = x.org_id \
                AND o.run_id = x.run_id AND o.employee_id = x.employee_id AND o.calculation_status <> 'VOID') \
              AND (r.pay_group_id IS NULL OR r.pay_group_id = COALESCE(( \
                SELECT m.pay_group_id FROM employee_pay_group_assignments m \
                JOIN pay_groups g ON g.org_id = m.org_id AND g.id = m.pay_group_id \
                JOIN pay_groups own ON own.org_id = g.org_id AND own.legal_entity_id = g.legal_entity_id \
                JOIN employees e ON e.org_id = m.org_id AND e.id = m.employee_id \
                WHERE m.org_id = x.org_id AND m.employee_id = x.employee_id AND own.id = r.pay_group_id \
                  AND m.superseded_at IS NULL AND m.effective_from <= LEAST(r.period_end, e.exit_on) \
                  AND (m.effective_to_exclusive IS NULL \
                       OR m.effective_to_exclusive > GREATEST(r.period_start, e.hire_on)) \
                ORDER BY m.effective_from, m.id LIMIT 1), r.pay_group_id)) AND NOT ",
            // A rejected settlement is replaced from its exit case, which then pays these days.
            final_pay!(
                "x.org_id", "x.employee_id",
                "(SELECT g.legal_entity_id FROM pay_groups g WHERE g.org_id = r.org_id AND g.id = r.pay_group_id)",
                "r.period_start", "r.period_end",
                "f.status = 'REJECTED' AND t.superseded_at IS NULL AND c.status NOT IN ('REJECTED', 'CANCELLED')"
            )
        )
    };
}

/// Whether another run already pays the person of line `x` for days of its run `r`: a regular
/// run of the same legal entity that was closed, or a settlement of the remaining pay.
macro_rules! paid_elsewhere {
    () => {
        concat!(
            "(EXISTS (SELECT 1 FROM payroll_draft_lines o \
               JOIN payroll_draft_runs p ON p.org_id = o.org_id AND p.id = o.run_id \
               WHERE o.org_id = x.org_id AND o.employee_id = x.employee_id AND o.run_id <> x.run_id \
                 AND o.calculation_status <> 'VOID' AND COALESCE(p.kind, 'REGULAR') = 'REGULAR' \
                 AND p.period_start <= r.period_end AND p.period_end >= r.period_start \
                 AND p.status NOT IN ('STAGED', 'BLOCKED_LEGAL_GATE', 'READY_FOR_REVIEW', 'VOID') \
                 AND NOT EXISTS (SELECT 1 FROM pay_groups a JOIN pay_groups b ON b.org_id = a.org_id \
                   WHERE a.org_id = r.org_id AND a.id = r.pay_group_id AND b.id = p.pay_group_id \
                     AND a.legal_entity_id <> b.legal_entity_id)) OR ",
            final_pay_settled!(
                "x.org_id", "x.employee_id",
                "(SELECT g.legal_entity_id FROM pay_groups g WHERE g.org_id = r.org_id AND g.id = r.pay_group_id)",
                "r.period_start", "r.period_end"
            ),
            ")"
        )
    };
}

/// Asks, once a settlement, for a review of the pay of someone on the roster of run `$1` whom a
/// settlement at the bank keeps off it though their exit was withdrawn. It names no line: the
/// run has none of theirs, or a voided one that would hide it.
pub(in crate::roster) const REVIEW_WITHDRAWN_EXITS_SQL: &str = concat!(
    "INSERT INTO payroll_run_exceptions (org_id, run_id, employee_id, employee_display_name, kind, severity, summary_ko, detail) \
     SELECT r.org_id, r.id, x.employee_id, x.employee_display_name, 'PRORATION', 'warn', \
            'exit_withdrawn_after_settlement', jsonb_build_object('settlement_run_id', f.id) \
     FROM payroll_draft_runs r \
     JOIN payroll_draft_runs f ON f.org_id = r.org_id AND f.pay_group_id = r.pay_group_id AND f.kind = 'EXIT_SETTLEMENT' \
      AND f.status NOT IN ('VOID', 'REJECTED') AND f.period_end BETWEEN r.period_start AND r.period_end \
     JOIN payroll_draft_lines x ON x.org_id = f.org_id AND x.run_id = f.id AND x.calculation_status <> 'VOID' \
     JOIN payroll_exit_payment_statements t ON t.org_id = f.org_id AND t.run_id = f.id AND t.component = 'FINAL_PAY' \
     JOIN employee_exit_cases c ON c.org_id = t.org_id AND c.id = t.case_id AND c.status IN ('REJECTED', 'CANCELLED') \
     WHERE r.id = $1 AND r.kind = 'REGULAR' \
       AND EXISTS (SELECT 1 FROM payroll_disbursements d WHERE d.org_id = f.org_id AND d.run_id = f.id \
                   AND d.status IN ('SUBMITTED_TO_BANK', 'PAID')) \
       AND NOT EXISTS (SELECT 1 FROM payroll_draft_lines o WHERE o.org_id = r.org_id AND o.run_id = r.id \
                       AND o.employee_id = x.employee_id AND o.calculation_status <> 'VOID') \
       AND NOT EXISTS (SELECT 1 FROM payroll_run_exceptions e WHERE e.run_id = r.id \
                       AND e.detail->>'settlement_run_id' = f.id::text) AND ",
    on_roster!()
);

/// Whether some line of the run waits for closed attendance, or one taken out belongs on it again.
pub(in crate::roster) const ATTENDANCE_CHANGED_SQL: &str = concat!(
    "SELECT EXISTS (",
    changed_lines!(),
    ") OR EXISTS (",
    returned_lines!(),
    " AND NOT ",
    paid_elsewhere!(),
    ")"
);

/// The run's lines whose time a close must give again.
pub(in crate::roster) const CHANGED_LINES_SQL: &str =
    concat!("SELECT DISTINCT id FROM (", changed_lines!(), ") changed");

/// Whether a line reads a close that has no current snapshot again: its month is open.
pub(in crate::roster) const MONTH_OPEN_SQL: &str = concat!(
    "SELECT EXISTS (",
    stale_closed_lines!(concat!(
        " AND NOT EXISTS (SELECT 1 FROM attendance_close_snapshots n \
           WHERE n.org_id = s.org_id AND n.close_id = s.close_id AND NOT ",
        snapshot_changed!("n"),
        ")"
    )),
    ")"
);

/// Of the changed lines `$1`, those of someone no longer on the run's roster: not employed in
/// its pay period, or with no assignment over it (in the pay group's legal entity, for a group
/// run), even where the new close still holds them. The line leaves the run as the roster
/// retracts a leaver, and keeps the reason, the record [`returned_lines`] reads. Someone still on
/// the roster stays, even with no day to work in an arrears attendance period. Returns the lines
/// it takes out.
pub(in crate::roster) const RETRACT_LEAVERS_SQL: &str = concat!(
    "UPDATE payroll_draft_lines x SET calculation_status = 'VOID', \
       blockers = '[\"LEFT_ROSTER_AFTER_CLOSE\"]'::jsonb, updated_at = now() \
     FROM payroll_draft_runs r \
     WHERE r.org_id = x.org_id AND r.id = x.run_id AND x.id = ANY($1) AND x.calculation_status <> 'VOID' \
       AND NOT ",
    on_roster!(),
    " RETURNING x.id"
);

/// The lines taken out whose person belongs on the run again, and whether another
/// run pays them.
pub(in crate::roster) const RETURNED_LINES_SQL: &str = concat!(
    "SELECT x.id, ",
    paid_elsewhere!(),
    " FROM payroll_draft_lines x \
      JOIN payroll_draft_runs r ON r.org_id = x.org_id AND r.id = x.run_id WHERE x.id IN (",
    returned_lines!(),
    ") ORDER BY x.id"
);

/// A changed line of someone on the roster who is not employed or not placed yet on any day of the attendance
/// period, which the new close so holds for no day: their attendance time is none, read from
/// the same closes, now current, so the line stays tracked. `$1` is the run.
pub(in crate::roster) const NO_ATTENDANCE_DAYS_SQL: &str = concat!(
    "UPDATE payroll_draft_lines x SET work_days = 0, work_days_exact = 0, regular_hours = 0, \
       regular_minutes = 0, overtime_hours = 0, overtime_minutes = 0, night_hours = 0, night_minutes = 0, \
       holiday_hours = 0, holiday_minutes = 0, holiday_overtime_minutes = 0, updated_at = now(), blockers = '[]'::jsonb, \
       attendance_snapshot_ids = ARRAY(SELECT DISTINCT n.id FROM unnest(x.attendance_snapshot_ids) sid \
         JOIN attendance_close_snapshots s ON s.org_id = x.org_id AND s.id = sid \
         JOIN attendance_close_snapshots n ON n.org_id = s.org_id AND n.close_id = s.close_id \
         WHERE NOT ",
    snapshot_changed!("n"),
    " ORDER BY n.id) \
     FROM payroll_draft_runs r, employees e \
     WHERE r.org_id = x.org_id AND r.id = x.run_id AND e.org_id = x.org_id AND e.id = x.employee_id \
       AND x.id IN (",
    changed_lines!(),
    ") AND ",
    held_from!(
        "COALESCE(r.variable_period_start, r.period_start)",
        "x.attendance_source_row_count + x.attendance_event_count = 0"
    ),
    " > LEAST(COALESCE(r.variable_period_end, r.period_end), e.exit_on)"
);

/// Rewrites the time of a run's stale or waiting lines from the current snapshots,
/// where those hold the line's whole attendance period; `$1` is the org and `$2` the run. Someone
/// no longer on the roster keeps the old close: the current one may hold their days only up to a
/// wrong exit date, and the line, put back, would pass for one that read it whole.
pub(in crate::roster) const REFRESH_CLOSED_TIME_SQL: &str = concat!(
    "WITH stale AS MATERIALIZED (",
    "SELECT x.id, x.employee_id, x.attendance_source_row_count + x.attendance_event_count = 0 AS bare \
     FROM payroll_draft_lines x JOIN payroll_draft_runs r ON r.org_id = x.org_id AND r.id = x.run_id \
     WHERE x.org_id = $1 AND x.run_id = $2 AND x.calculation_status <> 'VOID' \
       AND (x.blockers ? 'ATTENDANCE_NOT_CLOSED' OR x.time_source = 'CLOSED_ATTENDANCE' AND EXISTS ( \
         SELECT 1 FROM attendance_close_snapshots s WHERE s.org_id = x.org_id \
           AND s.id = ANY(x.attendance_snapshot_ids) AND s.superseded_at IS NOT NULL)) AND ",
    on_roster!(),
    "), period AS MATERIALIZED (",
    attendance_period!(),
    ") UPDATE payroll_draft_lines l SET work_days = c.work_days, work_days_exact = c.work_days, \
       regular_hours = c.regular_minutes / 60.0, regular_minutes = c.regular_minutes, \
       overtime_hours = c.overtime_minutes / 60.0, overtime_minutes = c.overtime_minutes, \
       night_hours = c.night_minutes / 60.0, night_minutes = c.night_minutes, \
       holiday_hours = c.holiday_minutes / 60.0, holiday_minutes = c.holiday_minutes, \
       holiday_overtime_minutes = c.holiday_overtime_minutes, attendance_snapshot_ids = c.snapshot_ids, \
       time_source = 'CLOSED_ATTENDANCE', blockers = '[]'::jsonb, updated_at = now() \
     FROM stale CROSS JOIN period p CROSS JOIN LATERAL (",
    closed_time!("stale.employee_id", "stale.bare"),
    ") c WHERE l.id = stale.id"
);
