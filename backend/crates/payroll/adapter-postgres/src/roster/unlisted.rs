// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days of a pay group's people that no run lists. A move between groups whose months end on
//! different days leaves some, and nobody would notice them unpaid.

/// Asks about each person in the pay group of run `$1`, everyone where the legal entity has no
/// other group, who has no line on it and worked for the entity on days that no other regular run
/// lists and no final pay settles, and names those days. A run without a pay group lists once
/// closed, as where a second line is refused. The other group they were in by a day decides about
/// it, and is named, until its run closes or lists them. Days that change are asked about again.
/// None left empties the record, which no longer counts: a run's exceptions are never deleted.
pub(in crate::roster) const ASK_ABOUT_UNLISTED_DAYS_SQL: &str = concat!(
    r"WITH absent AS MATERIALIZED (
        SELECT r.org_id, r.id AS run_id, r.period_start, g.id AS group_id, g.legal_entity_id, e.id AS employee_id, own.*
        FROM payroll_draft_runs r
        JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        JOIN employees e ON e.org_id = r.org_id AND e.merged_into_employee_id IS NULL
         AND e.employment_status <> 'VOIDED' AND NOT (e.employment_status = 'EXITED' AND e.exit_on IS NULL)
        CROSS JOIN LATERAL (SELECT GREATEST(r.period_start, e.hire_on) AS first, LEAST(r.period_end, e.exit_on) AS last) own
        WHERE r.id = $1 AND r.kind = 'REGULAR'
          AND NOT EXISTS (
            SELECT 1 FROM payroll_draft_lines l WHERE l.org_id = r.org_id AND l.run_id = r.id
              AND l.employee_id = e.id AND l.calculation_status <> 'VOID')
          AND (NOT EXISTS (
            SELECT 1 FROM pay_groups b
            WHERE b.org_id = g.org_id AND b.legal_entity_id = g.legal_entity_id AND b.id <> g.id)
            OR EXISTS (
            SELECT 1 FROM employee_pay_group_assignments m
            WHERE m.org_id = r.org_id AND m.employee_id = e.id AND m.pay_group_id = g.id AND m.superseded_at IS NULL
              AND m.effective_from <= own.last
              AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > own.first)))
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
    r"), missing AS (
        SELECT x.org_id, x.employee_id, d.day, before.id IS NOT NULL AS awaits, before.name AS group_name
        FROM absent x
        CROSS JOIN LATERAL (SELECT x.first + n AS day FROM generate_series(0, x.last - x.first) n) d
        LEFT JOIN LATERAL (
            SELECT b.id, CASE WHEN b.sensitive IS FALSE THEN b.name END AS name,
                   LEAST(d.day, m.effective_to_exclusive - 1) AS last_day
            FROM employee_pay_group_assignments m JOIN pay_groups b ON b.org_id = m.org_id AND b.id = m.pay_group_id
            WHERE m.org_id = x.org_id AND m.employee_id = x.employee_id AND m.superseded_at IS NULL
              AND b.id <> x.group_id AND b.legal_entity_id = x.legal_entity_id AND m.effective_from <= d.day
              AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > x.period_start)
            ORDER BY m.effective_from DESC, m.id DESC LIMIT 1
        ) before ON NOT EXISTS (
            SELECT 1 FROM payroll_draft_runs p
            WHERE p.org_id = x.org_id AND p.pay_group_id = before.id AND p.kind = 'REGULAR' AND p.status <> 'VOID'
              AND before.last_day BETWEEN p.period_start AND p.period_end
              AND (p.status NOT IN ('STAGED', 'BLOCKED_LEGAL_GATE', 'READY_FOR_REVIEW') OR EXISTS (
                  SELECT 1 FROM payroll_draft_lines o WHERE o.org_id = p.org_id AND o.run_id = p.id
                    AND o.employee_id = x.employee_id AND o.calculation_status <> 'VOID')))
        WHERE EXISTS (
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
              AND p.status <> 'VOID' AND (b.legal_entity_id = x.legal_entity_id
                OR b.id IS NULL AND p.status NOT IN ('STAGED', 'BLOCKED_LEGAL_GATE', 'READY_FOR_REVIEW')))
    ), spans AS (
        SELECT org_id, employee_id, awaits, group_name, unnest(range_agg(daterange(day, day, '[]'))) AS days
        FROM missing GROUP BY org_id, employee_id, awaits, group_name
    ), found AS (
        SELECT org_id, employee_id, jsonb_strip_nulls(jsonb_build_object(
            'unlisted_days', jsonb_agg(span ORDER BY days) FILTER (WHERE NOT awaits),
            'awaited_days', jsonb_agg(span ORDER BY days) FILTER (WHERE awaits))) AS detail
        FROM spans CROSS JOIN LATERAL jsonb_build_object(
            'from', lower(days), 'to', upper(days) - 1, 'pay_group', group_name) span
        GROUP BY org_id, employee_id
    ), asked AS (
        SELECT x.id, x.employee_id, COALESCE(found.detail, jsonb_build_object('unlisted_days', '[]'::jsonb)) AS detail
        FROM payroll_run_exceptions x LEFT JOIN found ON found.employee_id = x.employee_id
        WHERE x.run_id = $1 AND x.carried_from_run_id IS NULL AND x.detail ?| '{unlisted_days,awaited_days}'
    ), changed AS (
        UPDATE payroll_run_exceptions x
        SET detail = asked.detail, status = 'OPEN', resolved_by = NULL, resolved_at = NULL,
            resolved_reason = NULL, updated_at = now()
        FROM asked WHERE x.id = asked.id AND x.detail <> asked.detail
    )
    INSERT INTO payroll_run_exceptions
        (org_id, run_id, employee_id, employee_display_name, kind, severity, summary_ko, detail)
    SELECT found.org_id, $1, found.employee_id, n.name, 'PRORATION', 'warn', 'days_not_listed', found.detail
    FROM found JOIN person_employees_current n ON n.org_id = found.org_id AND n.id = found.employee_id
    WHERE NOT EXISTS (SELECT 1 FROM asked WHERE asked.employee_id = found.employee_id)"
);
