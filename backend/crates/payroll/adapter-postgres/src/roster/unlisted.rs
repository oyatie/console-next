// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days of a pay group's people that no run lists, or that one lists at zero because their closed
//! month holds no record of a planned day. A move between groups whose months end on different days
//! leaves the first and a close before the month ends the second, and nobody would notice them unpaid.

/// The months of another group `b` that the membership `m` touches: `month.since` up to `month.until`, or on where
/// that is none. Its run lists whoever is in it for the whole of each.
macro_rules! months_of_the_group {
    () => {
        "CROSS JOIN LATERAL (SELECT CASE b.base_period->>'start_day' WHEN 'FIRST' THEN 0 ELSE (b.base_period->>'start_day')::int - 1 END AS skipped) start \
         CROSS JOIN LATERAL (SELECT date_trunc('month', m.effective_from - start.skipped)::date + start.skipped AS since, \
             (date_trunc('month', m.effective_to_exclusive - 1 - start.skipped) + interval '1 month')::date + start.skipped AS until) month"
    };
}

/// Asks about each person in the pay group of run `$1`, or in no group of the legal entity, who
/// has no line on it and worked for the entity on days that no other regular run
/// lists and no final pay settles, and names those days. A line on an open run counts only while
/// the person is still in its group, as the close takes anyone else off; a run without a pay group
/// lists once closed, as where a second line is refused. A day is left to another group they were
/// in, which is named, only within that group's own month and until its run closes or lists them:
/// that run then asks about the day itself. Days that change are asked about again. None left
/// empties the record, which no longer counts: a run's exceptions are never deleted.
///
/// Whoever is in another group is that group's business in its months, and before them where it has
/// a run for the day. A day this run asked about already stays with it before those months, and in an
/// earlier month of its own too: a group founded since may have no run that would ask.
///
/// The group's approved runs can no longer ask, so this one asks about the days of their months
/// too, for someone registered since. Their first group asks even about days before they joined
/// it, as nobody joins a group within a month it has closed. A day that another run names is
/// asked about there alone.
///
/// The days its lines hold without a record are a question of their own, see `uncounted_days`.
///
/// Nobody is asked about before the day they are hired, as no roster lists them until then: the
/// run is approved without them, and the next one asks. Whoever is placed only later is asked about
/// from the hire on: the entity they are placed at first is the one that employed them.
macro_rules! days_not_listed {
    ($then:literal) => { concat!(
    r#"WITH runs AS MATERIALIZED (
        SELECT r.org_id, r.id, r.period_start, r.period_end, g.id AS group_id, g.legal_entity_id
        FROM payroll_draft_runs c
        JOIN payroll_draft_runs r ON "#, asked_runs!(), r#"
        JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        WHERE c.id = $1 AND c.kind = 'REGULAR'
    ), late AS MATERIALIZED (
        SELECT a.org_id, a.legal_entity_id, a.employee_id, e.hire_on, a.valid_from AS placed_on
        FROM runs r
        JOIN employment_assignments a ON a.org_id = r.org_id AND a.legal_entity_id = r.legal_entity_id AND a.superseded_at IS NULL
        JOIN employees e ON e.org_id = a.org_id AND e.id = a.employee_id AND e.hire_on < a.valid_from
        WHERE r.id = $1 AND a.cause IN ('HIRE', 'SETUP_BIND') AND NOT EXISTS (
            SELECT 1 FROM employment_assignments f
            WHERE f.org_id = a.org_id AND f.employee_id = a.employee_id AND f.superseded_at IS NULL AND f.valid_from < a.valid_from)
    ), named AS MATERIALIZED (
        SELECT q.run_id = c.id AS own, q.employee_id, g.legal_entity_id, days."from", days."to"
        FROM payroll_draft_runs c
        JOIN payroll_run_exceptions q ON q.org_id = c.org_id AND q.carried_from_run_id IS NULL
        JOIN payroll_draft_runs r ON r.org_id = q.org_id AND r.id = q.run_id AND r.status <> 'VOID'
        JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        CROSS JOIN LATERAL jsonb_to_recordset(COALESCE(q.detail->'unlisted_days', '[]')
            || COALESCE(q.detail->CASE WHEN q.run_id = c.id THEN 'awaited_days' ELSE 'uncounted_days' END, '[]')) days("from" date, "to" date)
        WHERE c.id = $1
    ), bare AS MATERIALIZED (
        -- Whom the entity employed in each run's period, less whom the run lists and whom only another group pays:
        -- lists compared once, however few lines the database's statistics expect of a run made a moment ago.
        SELECT r.id AS run_id, a.employee_id
        FROM runs r
        JOIN (SELECT org_id, legal_entity_id, employee_id, valid_from, valid_to FROM employment_assignments WHERE superseded_at IS NULL
              UNION ALL SELECT org_id, legal_entity_id, employee_id, hire_on, placed_on FROM late) a ON a.org_id = r.org_id AND a.legal_entity_id = r.legal_entity_id
         AND a.valid_from <= r.period_end AND (a.valid_to IS NULL OR a.valid_to > r.period_start)
        EXCEPT
        SELECT listed.run_id, listed.employee_id FROM payroll_draft_lines listed
        WHERE listed.run_id = ANY(ARRAY(SELECT id FROM runs)) AND listed.calculation_status <> 'VOID'
        EXCEPT (
            SELECT r.id, m.employee_id FROM runs r
            JOIN pay_groups b ON b.org_id = r.org_id AND b.legal_entity_id = r.legal_entity_id AND b.id <> r.group_id
            JOIN employee_pay_group_assignments m ON m.org_id = b.org_id AND m.pay_group_id = b.id AND m.superseded_at IS NULL
            "#, months_of_the_group!(), "
            WHERE month.since <= r.period_start AND (month.until IS NULL OR month.until > r.period_end)
            EXCEPT
            SELECT r.id, m.employee_id FROM runs r
            JOIN employee_pay_group_assignments m ON m.org_id = r.org_id AND m.pay_group_id = r.group_id AND m.superseded_at IS NULL
             AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > r.period_start)
            EXCEPT
            SELECT r.id, n.employee_id FROM runs r JOIN named n ON n.own AND n.legal_entity_id = r.legal_entity_id)
    ), absent AS MATERIALIZED (
        SELECT r.org_id, r.id AS run_id, r.group_id, r.legal_entity_id, e.id AS employee_id,
               e.hire_on, e.exit_on, late.placed_on, own.*, EXISTS (
            SELECT 1 FROM employee_pay_group_assignments m
            WHERE m.org_id = r.org_id AND m.employee_id = e.id AND m.pay_group_id = r.group_id AND m.superseded_at IS NULL
              AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > own.first)
              AND (m.effective_from <= own.last OR NOT EXISTS (
                SELECT 1 FROM employee_pay_group_assignments f JOIN pay_groups b ON b.org_id = f.org_id AND b.id = f.pay_group_id
                WHERE f.org_id = m.org_id AND f.employee_id = m.employee_id AND f.superseded_at IS NULL
                  AND b.legal_entity_id = r.legal_entity_id AND f.effective_from < m.effective_from
                  AND (f.effective_to_exclusive IS NULL OR f.effective_to_exclusive > own.first)))) AS member
        FROM bare
        JOIN runs r ON r.id = bare.run_id
        JOIN employees e ON e.org_id = r.org_id AND e.id = bare.employee_id AND e.merged_into_employee_id IS NULL
         AND e.employment_status <> 'VOIDED' AND NOT (e.employment_status = 'EXITED' AND e.exit_on IS NULL)
         AND (e.hire_on IS NULL OR e.hire_on <= entity_today())
        LEFT JOIN late ON late.employee_id = e.id
        CROSS JOIN LATERAL (SELECT GREATEST(r.period_start, e.hire_on) AS first, LEAST(r.period_end, e.exit_on) AS last) own
        WHERE NOT ",
    final_pay_settled!(
        "r.org_id",
        "e.id",
        "r.legal_entity_id",
        "r.period_start",
        "r.period_end"
    ),
    " AND NOT ",
    // A rejected settlement is replaced from its exit case, which then pays these days.
    final_pay!(
        "r.org_id",
        "e.id",
        "r.legal_entity_id",
        "r.period_start",
        "r.period_end",
        "f.status = 'REJECTED' AND t.superseded_at IS NULL AND c.status NOT IN ('REJECTED', 'CANCELLED')"
    ),
    "), ",
    uncounted_days!(),
    r#", missing AS (
        SELECT x.org_id, x.employee_id, d.day, before.id AS awaited, before.name AS group_name
        FROM absent x
        CROSS JOIN LATERAL (SELECT x.first + n AS day FROM generate_series(0, x.last - x.first) n) d
        CROSS JOIN LATERAL (SELECT EXISTS (
            SELECT 1 FROM named n WHERE n.own AND n.employee_id = x.employee_id AND d.day BETWEEN n."from" AND n."to") AS already) ours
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
        WHERE (x.run_id <> $1 AND ours.already
           OR CASE WHEN x.member THEN x.run_id = $1 OR before.id IS NULL ELSE NOT EXISTS (
            SELECT 1 FROM employee_pay_group_assignments m JOIN pay_groups b ON b.org_id = m.org_id AND b.id = m.pay_group_id
            "#, months_of_the_group!(), r#"
            WHERE m.org_id = x.org_id AND m.employee_id = x.employee_id AND m.superseded_at IS NULL
              AND b.id <> x.group_id AND b.legal_entity_id = x.legal_entity_id AND (month.until IS NULL OR d.day < month.until)
              AND (d.day >= month.since OR NOT ours.already AND EXISTS (
                SELECT 1 FROM payroll_draft_runs p
                WHERE p.org_id = x.org_id AND p.pay_group_id = b.id AND p.kind = 'REGULAR' AND p.status <> 'VOID'
                  AND d.day BETWEEN p.period_start AND p.period_end))) END)
          AND NOT EXISTS (
            SELECT 1 FROM named n WHERE NOT n.own AND n.employee_id = x.employee_id AND n.legal_entity_id = x.legal_entity_id
              AND d.day BETWEEN n."from" AND n."to")
          AND (d.day < x.placed_on OR EXISTS (
            SELECT 1 FROM employment_assignments a
            WHERE a.org_id = x.org_id AND a.employee_id = x.employee_id AND a.superseded_at IS NULL
              AND a.legal_entity_id = x.legal_entity_id
              AND a.valid_from <= d.day AND (a.valid_to IS NULL OR a.valid_to > d.day)))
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
               NULL::bigint AS minutes, NULL AS counted_in, NULL::uuid AS answer, NULL::date AS placed_from, unnest(range_agg(daterange(day, day, '[]'))) AS days
        FROM missing GROUP BY org_id, employee_id, awaited, group_name
        UNION ALL
        SELECT org_id, employee_id, 'uncounted', NULL, minutes, counted_in, answer, placed_from, days FROM uncounted
    ), found AS (
        SELECT org_id, employee_id, why = 'uncounted' AS uncounted, answer, jsonb_strip_nulls(jsonb_build_object(
            'unlisted_days', jsonb_agg(span ORDER BY days) FILTER (WHERE why = 'unlisted'),
            'awaited_days', jsonb_agg(span ORDER BY days) FILTER (WHERE why = 'awaited'),
            'uncounted_days', jsonb_agg(span ORDER BY days) FILTER (WHERE why = 'uncounted'))) AS detail
        FROM spans CROSS JOIN LATERAL jsonb_build_object(
            'from', lower(days), 'to', upper(days) - 1, 'pay_group', group_name, 'scheduled_minutes', minutes, 'counted_in', counted_in, 'placed_from', placed_from) span
        GROUP BY org_id, employee_id, why = 'uncounted', answer
    ), asked AS (
        SELECT x.id, x.employee_id, own.*, fresh.detail,
               -- A group's name is no part of the answer: only other days open the question again.
               own.answer IS NULL AND (x.detail - 'awaited_days', jsonb_path_query_array(x.detail, '$.awaited_days[*].keyvalue() ? (@.key != "pay_group").value'))
               <> (fresh.detail - 'awaited_days', jsonb_path_query_array(fresh.detail, '$.awaited_days[*].keyvalue() ? (@.key != "pay_group").value')) AS other_days
        FROM payroll_run_exceptions x
        CROSS JOIN LATERAL (SELECT x.detail ? 'uncounted_days' AS uncounted,
                                   CASE WHEN x.detail ? 'uncounted_days' AND x.status <> 'OPEN' THEN x.id END AS answer) own
        LEFT JOIN found ON found.employee_id = x.employee_id AND found.uncounted = own.uncounted
         AND found.answer IS NOT DISTINCT FROM own.answer
        -- An answer about the same days keeps the hours it was given for.
        CROSS JOIN LATERAL (SELECT CASE WHEN own.answer IS NOT NULL
            AND jsonb_path_query_array(x.detail, '$.uncounted_days[*].keyvalue() ? (@.key != "scheduled_minutes").value')
              = jsonb_path_query_array(found.detail, '$.uncounted_days[*].keyvalue() ? (@.key != "scheduled_minutes").value')
            THEN x.detail ELSE COALESCE(found.detail, CASE WHEN own.uncounted THEN '{"unlisted_days": [], "uncounted_days": []}'
                                                               ELSE '{"unlisted_days": []}' END::jsonb) END AS detail) fresh
        -- A question with a line is about that line's pay, and ends with an empty list of days.
        WHERE x.run_id = $1 AND x.carried_from_run_id IS NULL AND x.line_id IS NULL AND x.detail ?| '{unlisted_days,awaited_days,uncounted_days}'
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
    WHERE found.answer IS NULL AND NOT EXISTS (SELECT 1 FROM asked
        WHERE asked.employee_id = found.employee_id AND asked.uncounted = found.uncounted AND asked.answer IS NULL)"
);

/// Whether asking now would open a question, for a read: it writes nothing and waits for nobody.
pub(in crate::roster) const UNLISTED_DAYS_CAME_UP_SQL: &str = days_not_listed!(
    " SELECT EXISTS (SELECT 1 FROM found WHERE found.answer IS NULL AND NOT EXISTS (
            SELECT 1 FROM asked WHERE asked.employee_id = found.employee_id AND asked.uncounted = found.uncounted
              AND asked.answer IS NULL AND NOT asked.other_days))"
);

/// What question `x` asks, with `no_pay_group` where nobody will pay the person either: no group of an employer that
/// has several holds them from the run's period on.
macro_rules! question_detail {
    () => {
        "x.detail || CASE WHEN x.detail ?| '{unlisted_days,awaited_days}' AND EXISTS ( \
             SELECT 1 FROM payroll_draft_runs r \
             JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id \
             JOIN pay_groups o ON o.org_id = g.org_id AND o.legal_entity_id = g.legal_entity_id AND o.id <> g.id \
             JOIN employees e ON e.org_id = x.org_id AND e.id = x.employee_id AND (e.exit_on IS NULL OR e.exit_on >= r.period_start) \
             WHERE r.id = x.run_id AND NOT EXISTS ( \
               SELECT 1 FROM employee_pay_group_assignments m JOIN pay_groups b ON b.org_id = m.org_id AND b.id = m.pay_group_id \
               WHERE m.org_id = e.org_id AND m.employee_id = e.id AND m.superseded_at IS NULL AND b.legal_entity_id = g.legal_entity_id \
                 AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > r.period_start))) \
           THEN '{\"no_pay_group\": true}'::jsonb ELSE '{}' END"
    };
}
pub(crate) use question_detail;
