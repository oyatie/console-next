-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Backfill active primary head appointments from current org_unit_revisions and workplaces.
-- migration-backfill: Seed active primary head appointments from current org_unit_revisions and workplaces.
SET LOCAL lock_timeout = '2s';

-- Migrations may run as a non-bypass owner against forced RLS.
DO $$
DECLARE
    tenant UUID;
    previous_org TEXT := current_setting('app.current_org', true);
BEGIN
    FOR tenant IN SELECT id FROM platform_list_organizations() LOOP
        PERFORM set_config('app.current_org', tenant::text, true);

        INSERT INTO org_unit_head_appointments (
            org_id,
            target_kind,
            target_id,
            employee_id,
            head_role,
            valid_from,
            created_by
        )
        SELECT
            h.org_id,
            'ORG_UNIT',
            h.org_unit_id,
            e.id,
            'PRIMARY',
            COALESCE(
                entity_try_iso_date(h.attributes->>'head_since'),
                entity_try_iso_date(h.attributes->>'effective_from'),
                (h.created_at AT TIME ZONE 'Asia/Seoul')::date
            ),
            h.actor_id
        FROM (
            SELECT DISTINCT ON (r.org_unit_id)
                r.org_id,
                r.org_unit_id,
                r.attributes,
                r.actor_id,
                r.created_at
            FROM org_unit_revisions r
            WHERE r.org_id = tenant
            ORDER BY r.org_unit_id, r.version DESC
        ) h
        JOIN employees e
            ON e.org_id = h.org_id
           AND h.attributes->>'head_employee_id' ~ '^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'
           AND e.id = (h.attributes->>'head_employee_id')::uuid
        WHERE COALESCE(h.attributes->>'status', '') <> 'dissolved'
          AND NOT EXISTS (
              SELECT 1
              FROM org_unit_head_appointments a
              WHERE a.org_id = h.org_id
                AND a.target_kind = 'ORG_UNIT'
                AND a.target_id = h.org_unit_id
                AND a.employee_id = e.id
                AND a.head_role = 'PRIMARY'
                AND a.valid_to IS NULL
          );

        INSERT INTO org_unit_head_appointments (
            org_id,
            target_kind,
            target_id,
            employee_id,
            head_role,
            valid_from
        )
        SELECT
            w.org_id,
            'WORKPLACE',
            w.id,
            e.id,
            'PRIMARY',
            COALESCE(w.head_since, (w.created_at AT TIME ZONE 'Asia/Seoul')::date)
        FROM workplaces w
        JOIN employees e
            ON e.org_id = w.org_id
           AND e.id = w.head_employee_id
        WHERE w.org_id = tenant
          AND w.voided_at IS NULL
          AND w.closed_on IS NULL
          AND w.head_employee_id IS NOT NULL
          AND NOT EXISTS (
              SELECT 1
              FROM org_unit_head_appointments a
              WHERE a.org_id = w.org_id
                AND a.target_kind = 'WORKPLACE'
                AND a.target_id = w.id
                AND a.employee_id = e.id
                AND a.head_role = 'PRIMARY'
                AND a.valid_to IS NULL
          );
    END LOOP;
    PERFORM set_config('app.current_org', COALESCE(previous_org, ''), true);
END $$;
