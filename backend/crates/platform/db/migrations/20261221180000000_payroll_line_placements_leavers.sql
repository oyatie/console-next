-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — A leaver's payroll line keeps the place they left from.
SET LOCAL lock_timeout = '2s';

-- Same columns and rule as before for anyone with a live assignment. Someone who
-- has left has none, so their current placement is the last assignment they
-- held; without it every leaver's line drops out of the join, and a scoped
-- approver can never see or decide a run that pays one.
CREATE OR REPLACE VIEW payroll_line_placements WITH (security_invoker=true) AS
SELECT l.org_id, l.run_id, l.id AS line_id, l.employee_id,
       l.legal_entity_id, l.workplace_id, a.workplace_id AS current_workplace_id
FROM payroll_draft_lines l
JOIN payroll_draft_runs r ON (r.org_id,r.id) = (l.org_id,l.run_id)
LEFT JOIN pay_groups g ON (g.org_id,g.id) = (r.org_id,r.pay_group_id)
JOIN workplaces owner ON (owner.org_id,owner.id,owner.legal_entity_id)
    = (l.org_id,l.workplace_id,l.legal_entity_id) AND owner.voided_at IS NULL
JOIN LATERAL (
    SELECT x.workplace_id, x.legal_entity_id FROM employment_assignments x
    WHERE (x.org_id,x.employee_id) = (l.org_id,l.employee_id) AND x.superseded_at IS NULL
      AND x.valid_from <= entity_today() AND (x.valid_to IS NULL OR x.valid_to > entity_today())
    UNION ALL
    (SELECT x.workplace_id, x.legal_entity_id FROM employment_assignments x
     WHERE (x.org_id,x.employee_id) = (l.org_id,l.employee_id) AND x.superseded_at IS NULL
       AND x.valid_to <= entity_today()
       AND NOT EXISTS (
           SELECT 1 FROM employment_assignments y
           WHERE (y.org_id,y.employee_id) = (l.org_id,l.employee_id) AND y.superseded_at IS NULL
             AND y.valid_from <= entity_today() AND (y.valid_to IS NULL OR y.valid_to > entity_today()))
     ORDER BY x.valid_to DESC, x.valid_from DESC, x.created_at DESC
     LIMIT 1)
) a ON true
JOIN workplaces live ON (live.org_id,live.id,live.legal_entity_id)
    = (l.org_id,a.workplace_id,a.legal_entity_id) AND live.voided_at IS NULL
WHERE l.calculation_status <> 'VOID'
  AND (r.pay_group_id IS NULL OR g.legal_entity_id = l.legal_entity_id);

GRANT SELECT ON payroll_line_placements TO console_rt;
