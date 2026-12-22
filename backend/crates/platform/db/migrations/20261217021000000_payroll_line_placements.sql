-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Resolve both ends of a payroll line under caller RLS.
SET LOCAL lock_timeout = '2s';

-- Keep missing or inconsistent assignments out of a scoped read. A whole-run
-- decision must also check that no line was lost in this join.
CREATE VIEW payroll_line_placements WITH (security_invoker=true) AS
SELECT l.org_id, l.run_id, l.id AS line_id, l.employee_id,
       l.legal_entity_id, l.workplace_id, a.workplace_id AS current_workplace_id
FROM payroll_draft_lines l
JOIN payroll_draft_runs r ON (r.org_id,r.id) = (l.org_id,l.run_id)
LEFT JOIN pay_groups g ON (g.org_id,g.id) = (r.org_id,r.pay_group_id)
JOIN workplaces owner ON (owner.org_id,owner.id,owner.legal_entity_id)
    = (l.org_id,l.workplace_id,l.legal_entity_id) AND owner.voided_at IS NULL
JOIN employment_assignments a ON (a.org_id,a.employee_id) = (l.org_id,l.employee_id)
    AND a.superseded_at IS NULL AND a.valid_from <= entity_today()
    AND (a.valid_to IS NULL OR a.valid_to > entity_today())
JOIN workplaces live ON (live.org_id,live.id,live.legal_entity_id)
    = (a.org_id,a.workplace_id,a.legal_entity_id) AND live.voided_at IS NULL
WHERE l.calculation_status <> 'VOID'
  AND (r.pay_group_id IS NULL OR g.legal_entity_id = l.legal_entity_id);

GRANT SELECT ON payroll_line_placements TO console_rt;
