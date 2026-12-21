-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Dated department evidence for attendance and payroll read projections.
SET LOCAL lock_timeout = '2s';

-- One half-open interval per effective change. Preserve an explicit unassignment
-- as a gap. A missing hire/revision never inherits the mutable employee head.
-- Both the canonical employment writer and HR lifecycle can record a transfer.
CREATE VIEW employee_department_spans WITH (security_invoker=true) AS
WITH changes AS (
    SELECT b.org_id, b.employee_id, (r.valid_from AT TIME ZONE 'Asia/Seoul')::date AS starts,
           CASE WHEN pg_input_is_valid(r.attributes->>'org_unit_id','uuid')
                THEN (r.attributes->>'org_unit_id')::uuid END AS unit_id,
           r.created_at, r.version AS seq, r.command_id AS source_id
    FROM employment_source_bindings b JOIN employment_revisions r
      ON (r.org_id,r.employment_id) = (b.org_id,b.employment_id)
    UNION ALL
    SELECT h.org_id, h.employee_id, entity_try_iso_date(h.effective_date),
           h.to_org_unit_id, h.created_at, 0, h.id
    FROM employee_lifecycle_events h
    WHERE h.state = 'APPLIED' AND h.event_type <> 'RESCIND'
      AND (h.to_org_unit_id IS DISTINCT FROM h.from_org_unit_id
           OR h.to_org_unit IS DISTINCT FROM h.from_org_unit)
      AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v
                      WHERE v.org_id = h.org_id AND v.voids_event_id = h.id AND v.state = 'APPLIED')
), daily AS (
    SELECT DISTINCT ON (org_id,employee_id,starts) org_id, employee_id, starts, unit_id
    FROM changes WHERE starts IS NOT NULL
    ORDER BY org_id,employee_id,starts,created_at DESC,seq DESC,source_id DESC
)
SELECT org_id, employee_id, unit_id, starts AS valid_from,
       lead(starts) OVER (PARTITION BY org_id,employee_id ORDER BY starts) AS valid_to
FROM daily;

GRANT SELECT ON employee_department_spans TO console_rt;

-- Caller-supplied Cedar decisions, never a session setting. The site of the
-- granted department must match the corresponding assignment on each side.
-- Site-only readers keep their original fast path. The line must also agree
-- with the dated placement before it can be disclosed via a department.
CREATE FUNCTION payroll_register_lines(target_run uuid, grants jsonb)
RETURNS TABLE (org_id uuid, run_id uuid, line_id uuid, employee_id uuid,
               legal_entity_id uuid, workplace_id uuid)
LANGUAGE sql STABLE SECURITY INVOKER AS $$
    SELECT p.org_id,p.run_id,p.line_id,p.employee_id,p.legal_entity_id,p.workplace_id
    FROM payroll_line_placements p
    WHERE p.run_id = target_run
      AND grants->'workplaces' ? p.workplace_id::text
      AND grants->'workplaces' ? p.current_workplace_id::text
    UNION ALL
    SELECT p.org_id,p.run_id,p.line_id,p.employee_id,p.legal_entity_id,p.workplace_id
    FROM payroll_line_placements p
    JOIN employees e ON (e.org_id,e.id) = (p.org_id,p.employee_id)
    JOIN payroll_draft_lines l ON (l.org_id,l.id) = (p.org_id,p.line_id)
    JOIN payroll_draft_runs r ON (r.org_id,r.id) = (p.org_id,p.run_id)
    LEFT JOIN employee_department_spans d ON (d.org_id,d.employee_id) = (p.org_id,p.employee_id)
      AND d.valid_from <= r.period_end AND (d.valid_to IS NULL OR d.valid_to > r.period_end)
    WHERE p.run_id = target_run AND grants->'departments' <> '{}'::jsonb
      AND NOT (grants->'workplaces' ? p.workplace_id::text
               AND grants->'workplaces' ? p.current_workplace_id::text)
      AND (grants->'workplaces' ? p.current_workplace_id::text
           OR grants->'departments'->>e.org_unit_id::text = p.current_workplace_id::text)
      AND (grants->'workplaces' ? p.workplace_id::text OR (
           d.unit_id = l.org_unit_id AND grants->'departments'->>d.unit_id::text = p.workplace_id::text
           AND EXISTS (SELECT 1 FROM employment_assignments a
              WHERE (a.org_id,a.employee_id,a.workplace_id,a.legal_entity_id) =
                    (p.org_id,p.employee_id,p.workplace_id,p.legal_entity_id)
                AND a.superseded_at IS NULL AND a.valid_from <= r.period_end
                AND (a.valid_to IS NULL OR a.valid_to > r.period_end))))
$$;
GRANT EXECUTE ON FUNCTION payroll_register_lines(uuid,jsonb) TO console_rt;
