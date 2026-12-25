-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Same rows and columns as before, but each person's assignment is an index lookup of its own. Sorted as one set,
-- the view was rebuilt for every person until the tables first had statistics: right after a first import of
-- 2,000 people the roster counts took 18 seconds.
CREATE OR REPLACE VIEW employment_resolved_assignments WITH (security_invoker = true) AS
SELECT e.org_id, a.id, e.id AS employee_id, a.legal_entity_id, a.workplace_id, a.actor_id, a.command_id,
    a.valid_from, a.valid_to, s.employment_status
FROM employees e
CROSS JOIN LATERAL (
    SELECT entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AS employment_status
) s
CROSS JOIN LATERAL (
    SELECT either.* FROM (
        -- Today's interval, or an exited person's last.
        (SELECT p.id, p.legal_entity_id, p.workplace_id, p.actor_id, p.command_id, p.valid_from, p.valid_to
         FROM employment_assignments p
         WHERE p.org_id = e.org_id AND p.employee_id = e.id AND p.superseded_at IS NULL
             AND p.valid_from <= entity_today()
             AND (p.valid_to IS NULL OR p.valid_to > entity_today() OR s.employment_status = 'EXITED')
         ORDER BY p.valid_from DESC LIMIT 1)
        UNION ALL
        -- A pre-hire's first.
        (SELECT f.id, f.legal_entity_id, f.workplace_id, f.actor_id, f.command_id, f.valid_from, f.valid_to
         FROM employment_assignments f
         WHERE f.org_id = e.org_id AND f.employee_id = e.id AND f.superseded_at IS NULL
             AND f.valid_from > entity_today() AND s.employment_status = 'PRE_HIRE'
         ORDER BY f.valid_from LIMIT 1)
    ) either
    ORDER BY either.valid_from LIMIT 1
) a;

-- The same people as before; the workplace and its head are looked up for each person.
CREATE OR REPLACE FUNCTION supervised_without_department_employee_ids() RETURNS SETOF uuid
LANGUAGE sql STABLE SECURITY INVOKER AS $$
    SELECT a.employee_id
    FROM employment_resolved_assignments a
    JOIN employees emp ON emp.id = a.employee_id AND emp.org_id = a.org_id
    CROSS JOIN LATERAL (
        SELECT 1
        FROM workplaces w
        JOIN employees h ON h.id = w.head_employee_id AND h.org_id = w.org_id
        WHERE w.id = a.workplace_id AND w.org_id = a.org_id
          AND w.voided_at IS NULL
          AND w.closed_on IS NULL
          AND entity_employment_status_on(entity_today(), h.hire_on, h.exit_on, h.employment_status) NOT IN ('EXITED', 'VOIDED')
        LIMIT 1
    ) supervised
    WHERE emp.org_unit_id IS NULL
        OR EXISTS (
            SELECT 1
            FROM org_unit_placements p
            WHERE p.org_unit_id = emp.org_unit_id
              AND p.workplace_id = a.workplace_id
              AND p.represents_workplace
              AND p.valid_to IS NULL
        );
$$;
