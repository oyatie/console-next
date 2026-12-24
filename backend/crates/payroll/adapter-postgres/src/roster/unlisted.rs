// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days of a pay group's people that no run lists, or that one lists at zero because their closed
//! month holds no record of a planned day. A move between groups whose months end on different days
//! leaves the first and a close before the month ends the second, and nobody would notice them unpaid.

/// The runs whose days run `c` asks about: itself and its group's approved ones before it.
macro_rules! asked_runs {
    () => {
        "r.org_id = c.org_id AND r.pay_group_id = c.pay_group_id AND r.kind = c.kind \
         AND (r.id = c.id OR r.period_end < c.period_start \
              AND r.status IN ('APPROVED', 'DISBURSEMENT_SCHEDULED', 'PAID', 'ISSUED'))"
    };
}

/// Asks about each person in the pay group of run `$1`, everyone where the legal entity has no
/// other group, who has no line on it and worked for the entity on days that no other regular run
/// lists and no final pay settles, and names those days. A line on an open run counts only while
/// the person is still in its group, as the close takes anyone else off; a run without a pay group
/// lists once closed, as where a second line is refused. A day is left to another group they were
/// in, which is named, only within that group's own month and until its run closes or lists them:
/// that run then asks about the day itself. Days that change are asked about again. None left
/// empties the record, which no longer counts: a run's exceptions are never deleted.
///
/// The group's approved runs can no longer ask, so this one asks about the days of their months
/// too, for someone registered since. Their first group asks even about days before they joined
/// it, as nobody joins a group within a month it has closed. A day that another run names is
/// asked about there alone.
///
/// The lines of this run and of the last approved one give the days without a record, each asked
/// about by the run it had passed for when that run was calculated, else by the next. Fixed
/// monthly pay does not depend on them.
///
/// Nobody is asked about before the day they are hired, as no roster lists them until then: the
/// run is approved without them, and the next one asks.
macro_rules! days_not_listed {
    ($then:literal) => { concat!(
    "WITH absent AS MATERIALIZED (
        SELECT r.org_id, r.id AS run_id, g.id AS group_id, g.legal_entity_id, e.id AS employee_id,
               e.hire_on, e.exit_on, own.*
        FROM payroll_draft_runs c
        JOIN payroll_draft_runs r ON ", asked_runs!(), "
        JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        JOIN employees e ON e.org_id = r.org_id AND e.merged_into_employee_id IS NULL
         AND e.employment_status <> 'VOIDED' AND NOT (e.employment_status = 'EXITED' AND e.exit_on IS NULL)
         AND (e.hire_on IS NULL OR e.hire_on <= entity_today())
        CROSS JOIN LATERAL (SELECT GREATEST(r.period_start, e.hire_on) AS first, LEAST(r.period_end, e.exit_on) AS last) own
        WHERE c.id = $1 AND c.kind = 'REGULAR'
          AND NOT EXISTS (
            SELECT 1 FROM payroll_draft_lines l WHERE l.org_id = r.org_id AND l.run_id = r.id
              AND l.employee_id = e.id AND l.calculation_status <> 'VOID')
          AND (NOT EXISTS (
            SELECT 1 FROM pay_groups b
            WHERE b.org_id = g.org_id AND b.legal_entity_id = g.legal_entity_id AND b.id <> g.id)
            OR EXISTS (
            SELECT 1 FROM employee_pay_group_assignments m
            WHERE m.org_id = r.org_id AND m.employee_id = e.id AND m.pay_group_id = g.id AND m.superseded_at IS NULL
              AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > own.first)
              AND (m.effective_from <= own.last OR NOT EXISTS (
                SELECT 1 FROM employee_pay_group_assignments f JOIN pay_groups b ON b.org_id = f.org_id AND b.id = f.pay_group_id
                WHERE f.org_id = m.org_id AND f.employee_id = m.employee_id AND f.superseded_at IS NULL
                  AND b.legal_entity_id = g.legal_entity_id AND f.effective_from < m.effective_from
                  AND (f.effective_to_exclusive IS NULL OR f.effective_to_exclusive > own.first)))))
          AND NOT ",
    final_pay_settled!(
        "r.org_id",
        "e.id",
        "g.legal_entity_id",
        "r.period_start",
        "r.period_end"
    ),
    " AND NOT ",
    // A rejected settlement is replaced from its exit case, which then pays these days.
    final_pay!(
        "r.org_id",
        "e.id",
        "g.legal_entity_id",
        "r.period_start",
        "r.period_end",
        "f.status = 'REJECTED' AND t.superseded_at IS NULL AND c.status NOT IN ('REJECTED', 'CANCELLED')"
    ),
    r#"), named AS MATERIALIZED (
        SELECT q.employee_id, g.legal_entity_id, days."from", days."to"
        FROM payroll_draft_runs c
        JOIN payroll_run_exceptions q ON q.org_id = c.org_id AND q.run_id <> c.id AND q.carried_from_run_id IS NULL
        JOIN payroll_draft_runs r ON r.org_id = q.org_id AND r.id = q.run_id AND r.status <> 'VOID'
        JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        CROSS JOIN LATERAL jsonb_to_recordset(
            COALESCE(q.detail->'unlisted_days', '[]') || COALESCE(q.detail->'uncounted_days', '[]')) days("from" date, "to" date)
        WHERE c.id = $1
    ), latest AS MATERIALIZED (
        SELECT DISTINCT ON (r.id = c.id) r.id, r.org_id, r.pay_group_id, r.period_start, r.period_end,
               COALESCE(r.variable_period_start, r.period_start) AS first, COALESCE(r.variable_period_end, r.period_end) AS last, "#,
    calculated_on!("c"),
    " AS calculated_on
        FROM payroll_draft_runs c JOIN payroll_draft_runs r ON ",
    asked_runs!(),
    " WHERE c.id = $1 AND c.kind = 'REGULAR' ORDER BY r.id = c.id, r.period_end DESC
    ), uncounted AS (
        SELECT DISTINCT l.org_id, l.employee_id, d.work_date AS day, d.scheduled_minutes AS minutes
        FROM latest r
        JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        JOIN payroll_draft_lines l ON l.org_id = r.org_id AND l.run_id = r.id AND l.calculation_status <> 'VOID'
        JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id AND e.merged_into_employee_id IS NULL
        CROSS JOIN LATERAL (
            SELECT d.* FROM attendance_close_snapshot_days d
            WHERE d.org_id = l.org_id AND d.snapshot_id = ANY(l.attendance_snapshot_ids) AND d.employee_id = l.employee_id
              AND d.work_date BETWEEN r.first AND LEAST(r.last, e.exit_on, r.calculated_on - 1) AND ",
    unrecorded!(),
    // Without the fence the planner may start from everybody's days.
    " OFFSET 0) d
        WHERE NOT EXISTS (
            SELECT 1 FROM attendance_close_snapshot_days n
            JOIN attendance_close_snapshots o ON o.org_id = n.org_id AND o.id = n.snapshot_id
            JOIN attendance_close_snapshots t ON t.org_id = d.org_id AND t.id = d.snapshot_id
            WHERE n.org_id = d.org_id AND n.snapshot_id = ANY(l.attendance_snapshot_ids) AND n.employee_id = d.employee_id
              AND n.work_date = d.work_date AND o.taken_at > t.taken_at)
          AND NOT ",
    paid_by_the_month!(),
    " AND NOT ",
    final_pay_settled!(
        "r.org_id",
        "e.id",
        "g.legal_entity_id",
        "r.period_start",
        "r.period_end"
    ),
    r#" AND NOT EXISTS (
            SELECT 1 FROM named n WHERE n.employee_id = l.employee_id AND n.legal_entity_id = g.legal_entity_id
              AND d.work_date BETWEEN n."from" AND n."to")
    ), missing AS (
        SELECT x.org_id, x.employee_id, d.day, before.id AS awaited, before.name AS group_name
        FROM absent x
        CROSS JOIN LATERAL (SELECT x.first + n AS day FROM generate_series(0, x.last - x.first) n) d
        LEFT JOIN LATERAL (
            SELECT b.id, CASE WHEN b.sensitive IS FALSE THEN b.name END AS name
            FROM employee_pay_group_assignments m JOIN pay_groups b ON b.org_id = m.org_id AND b.id = m.pay_group_id
            CROSS JOIN LATERAL (
                SELECT LEAST(d.day, m.effective_to_exclusive - 1) AS last_day,
                       CASE b.base_period->>'start_day' WHEN 'FIRST' THEN 0 ELSE (b.base_period->>'start_day')::int - 1 END AS skipped
            ) own
            WHERE m.org_id = x.org_id AND m.employee_id = x.employee_id AND m.superseded_at IS NULL
              AND b.id <> x.group_id AND b.legal_entity_id = x.legal_entity_id AND m.effective_from <= d.day
              AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > x.first)
              AND d.day < (date_trunc('month', own.last_day - own.skipped) + interval '1 month')::date + own.skipped
              AND NOT EXISTS (
                SELECT 1 FROM payroll_draft_runs p
                WHERE p.org_id = x.org_id AND p.pay_group_id = b.id AND p.kind = 'REGULAR' AND p.status <> 'VOID'
                  AND own.last_day BETWEEN p.period_start AND p.period_end
                  AND (p.status NOT IN ('STAGED', 'BLOCKED_LEGAL_GATE', 'READY_FOR_REVIEW') OR EXISTS (
                      SELECT 1 FROM payroll_draft_lines o WHERE o.org_id = p.org_id AND o.run_id = p.id
                        AND o.employee_id = x.employee_id AND o.calculation_status <> 'VOID')))
            -- The group they were in first lists them for its whole month.
            ORDER BY m.effective_from, m.id LIMIT 1
        ) before ON TRUE
        WHERE (x.run_id = $1 OR before.id IS NULL)
          AND NOT EXISTS (
            SELECT 1 FROM named n WHERE n.employee_id = x.employee_id AND n.legal_entity_id = x.legal_entity_id
              AND d.day BETWEEN n."from" AND n."to")
          AND EXISTS (
            SELECT 1 FROM employment_assignments a
            WHERE a.org_id = x.org_id AND a.employee_id = x.employee_id AND a.superseded_at IS NULL
              AND a.legal_entity_id = x.legal_entity_id
              AND a.valid_from <= d.day AND (a.valid_to IS NULL OR a.valid_to > d.day))
          AND NOT EXISTS (
            SELECT 1 FROM payroll_draft_lines o
            JOIN payroll_draft_runs p ON p.org_id = o.org_id AND p.id = o.run_id
            LEFT JOIN pay_groups b ON b.org_id = p.org_id AND b.id = p.pay_group_id
            WHERE o.org_id = x.org_id AND o.employee_id = x.employee_id AND o.calculation_status <> 'VOID'
              AND COALESCE(p.kind, 'REGULAR') = 'REGULAR' AND d.day BETWEEN p.period_start AND p.period_end
              AND p.status <> 'VOID' AND (b.id IS NULL OR b.legal_entity_id = x.legal_entity_id)
              AND (p.status NOT IN ('STAGED', 'BLOCKED_LEGAL_GATE', 'READY_FOR_REVIEW') OR EXISTS (
                SELECT 1 FROM employee_pay_group_assignments m
                WHERE m.org_id = p.org_id AND m.employee_id = x.employee_id AND m.pay_group_id = p.pay_group_id
                  AND m.superseded_at IS NULL AND m.effective_from <= LEAST(p.period_end, x.exit_on)
                  AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > GREATEST(p.period_start, x.hire_on)))))
    ), spans AS (
        SELECT org_id, employee_id, CASE WHEN awaited IS NULL THEN 'unlisted' ELSE 'awaited' END AS why, group_name,
               NULL::bigint AS minutes, unnest(range_agg(daterange(day, day, '[]'))) AS days
        FROM missing GROUP BY org_id, employee_id, awaited, group_name
        UNION ALL
        SELECT org_id, employee_id, 'uncounted', NULL, sum(minutes), daterange(min(day), max(day), '[]')
        FROM (SELECT *, day - row_number() OVER (PARTITION BY org_id, employee_id ORDER BY day)::int AS run FROM uncounted) u
        GROUP BY org_id, employee_id, run
    ), found AS (
        SELECT org_id, employee_id, jsonb_strip_nulls(jsonb_build_object(
            'unlisted_days', jsonb_agg(span ORDER BY days) FILTER (WHERE why = 'unlisted'),
            'awaited_days', jsonb_agg(span ORDER BY days) FILTER (WHERE why = 'awaited'),
            'uncounted_days', jsonb_agg(span ORDER BY days) FILTER (WHERE why = 'uncounted'))) AS detail
        FROM spans CROSS JOIN LATERAL jsonb_build_object(
            'from', lower(days), 'to', upper(days) - 1, 'pay_group', group_name, 'scheduled_minutes', minutes) span
        GROUP BY org_id, employee_id
    ), asked AS (
        SELECT x.id, x.employee_id, fresh.detail,
               -- A group's name is no part of the answer: only other days open the question again.
               (x.detail - 'awaited_days', jsonb_path_query_array(x.detail, '$.awaited_days[*].keyvalue() ? (@.key != "pay_group").value'))
               <> (fresh.detail - 'awaited_days', jsonb_path_query_array(fresh.detail, '$.awaited_days[*].keyvalue() ? (@.key != "pay_group").value')) AS other_days
        FROM payroll_run_exceptions x LEFT JOIN found ON found.employee_id = x.employee_id
        CROSS JOIN LATERAL (SELECT COALESCE(found.detail, jsonb_build_object('unlisted_days', '[]'::jsonb)) AS detail) fresh
        WHERE x.run_id = $1 AND x.carried_from_run_id IS NULL AND x.detail ?| '{unlisted_days,awaited_days,uncounted_days}'
    )"#,
    $then
    ) };
}

pub(in crate::roster) const ASK_ABOUT_UNLISTED_DAYS_SQL: &str = days_not_listed!(
    ", changed AS (
        UPDATE payroll_run_exceptions x
        SET detail = asked.detail, status = 'OPEN', resolved_by = NULL, resolved_at = NULL,
            resolved_reason = NULL, updated_at = now()
        FROM asked WHERE x.id = asked.id AND asked.other_days
    ), renamed AS (
        UPDATE payroll_run_exceptions x SET detail = asked.detail, updated_at = now()
        FROM asked WHERE x.id = asked.id AND NOT asked.other_days AND x.detail <> asked.detail
    )
    INSERT INTO payroll_run_exceptions
        (org_id, run_id, employee_id, employee_display_name, kind, severity, summary_ko, detail)
    SELECT found.org_id, $1, found.employee_id, n.name, 'PRORATION', 'warn', 'days_not_listed', found.detail
    FROM found JOIN person_employees_current n ON n.org_id = found.org_id AND n.id = found.employee_id
    WHERE NOT EXISTS (SELECT 1 FROM asked WHERE asked.employee_id = found.employee_id)"
);

/// Whether asking now would open a question, for a read: it writes nothing and waits for nobody.
pub(in crate::roster) const UNLISTED_DAYS_CAME_UP_SQL: &str = days_not_listed!(
    " SELECT EXISTS (SELECT 1 FROM found WHERE NOT EXISTS (
            SELECT 1 FROM asked WHERE asked.employee_id = found.employee_id AND NOT asked.other_days))"
);
