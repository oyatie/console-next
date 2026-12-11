-- SPDX-License-Identifier: LicenseRef-Proprietary
-- contract-of: 20261209090001000
-- migration-class: contract — Reconcile head appointments with the legacy head columns the previous release kept writing alone.
-- migration-backfill: Re-run the head appointment backfill and end the appointments the legacy head columns no longer name.
-- Pending: not in migrations/, so it does not ship now. Move it into migrations/ under a
-- new version in the release after the one that shipped 20261209090001000: by then no pod
-- writes workplaces.head_employee_id or a department's head_employee_id without the rows.
-- Idempotent: a second run changes nothing.
-- It reconciles only targets whose rows are as the backfill left them; an older pod's legacy
-- write to a target the new release has already written to stays unreconciled.
SET LOCAL lock_timeout = '2s';

-- Migrations may run as a non-bypass owner against forced RLS: one tenant at a time, and
-- every statement also names the tenant for an owner that bypasses it.
--
-- A row is in effect on a day when valid_from <= day <= valid_to and its successor, if any,
-- starts after that day; a row superseded on or before its own start never takes effect
-- (the runtime role cannot delete it, so it marks such a row superseded by itself).
DO $$
DECLARE
    tenant UUID;
    today DATE := (now() AT TIME ZONE 'Asia/Seoul')::date;
    previous_org TEXT := current_setting('app.current_org', true);
    touched UUID[];
BEGIN
    FOR tenant IN SELECT id FROM platform_list_organizations() LOOP
        PERFORM set_config('app.current_org', tenant::text, true);

        -- A workplace an older pod closed has no head: every appointment ends the day before.
        UPDATE org_unit_head_appointments a
        SET valid_to = GREATEST(a.valid_from, w.closed_on - 1),
            superseded_by = CASE WHEN a.valid_from >= w.closed_on THEN a.id ELSE a.superseded_by END
        FROM workplaces w
        WHERE w.org_id = tenant
          AND w.closed_on IS NOT NULL
          AND a.org_id = tenant
          AND a.target_kind = 'WORKPLACE'
          AND a.target_id = w.id
          AND (a.valid_to IS NULL OR a.valid_to >= w.closed_on)
          AND (a.superseded_by IS NULL
               OR (SELECT s.valid_from FROM org_unit_head_appointments s
                   WHERE s.org_id = tenant AND s.id = a.superseded_by) > GREATEST(a.valid_from, w.closed_on));

        -- A target the appointment screen or a dated close has written holds more than the one
        -- open PRIMARY the backfill leaves. Its legacy head moves only for today, so it is no
        -- guide to those rows, and they stay as written.
        SELECT COALESCE(array_agg(x.target_id), '{}') INTO touched
        FROM (SELECT a.target_id
              FROM org_unit_head_appointments a
              WHERE a.org_id = tenant
              GROUP BY a.target_kind, a.target_id
              HAVING count(*) > 1
                  OR bool_or(a.valid_to IS NOT NULL OR a.superseded_by IS NOT NULL
                             OR a.head_role <> 'PRIMARY')) x;

        -- Today's PRIMARY that the legacy head no longer names ends the day before the legacy
        -- head's start, or yesterday when nobody is named.
        WITH legacy AS (
            SELECT 'ORG_UNIT'::text AS kind,
                   h.org_unit_id AS target,
                   CASE WHEN COALESCE(h.attributes->>'status', '') <> 'dissolved'
                         AND h.attributes->>'head_employee_id' ~ '^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'
                        THEN (h.attributes->>'head_employee_id')::uuid END AS head,
                   COALESCE(entity_try_iso_date(h.attributes->>'head_since'),
                            entity_try_iso_date(h.attributes->>'effective_from'),
                            (h.created_at AT TIME ZONE 'Asia/Seoul')::date) AS since,
                   h.actor_id AS actor
            FROM (SELECT DISTINCT ON (r.org_unit_id) r.org_unit_id, r.attributes, r.created_at, r.actor_id
                  FROM org_unit_revisions r
                  WHERE r.org_id = tenant
                  ORDER BY r.org_unit_id, r.version DESC) h
            UNION ALL
            SELECT 'WORKPLACE', w.id,
                   CASE WHEN w.voided_at IS NULL THEN w.head_employee_id END,
                   COALESCE(w.head_since, (w.created_at AT TIME ZONE 'Asia/Seoul')::date),
                   NULL::uuid
            FROM workplaces w
            WHERE w.org_id = tenant AND w.closed_on IS NULL
        ), ending AS (
            SELECT l.kind, l.target, l.head,
                   CASE WHEN l.head IS NULL THEN today ELSE l.since END AS on_day
            FROM legacy l
            WHERE l.target <> ALL (touched)
        )
        UPDATE org_unit_head_appointments a
        SET valid_to = GREATEST(a.valid_from, e.on_day - 1),
            superseded_by = CASE WHEN a.valid_from >= e.on_day THEN a.id ELSE a.superseded_by END
        FROM ending e
        WHERE a.org_id = tenant
          AND a.target_kind = e.kind
          AND a.target_id = e.target
          AND a.head_role = 'PRIMARY'
          AND a.employee_id IS DISTINCT FROM e.head
          AND a.valid_from <= today
          AND (a.valid_to IS NULL OR a.valid_to >= today)
          AND (a.superseded_by IS NULL
               OR (SELECT s.valid_from FROM org_unit_head_appointments s
                   WHERE s.org_id = tenant AND s.id = a.superseded_by) > today);

        -- The backfill again, for a legacy head with no PRIMARY in effect today (or on its
        -- start, when that is later). A PRIMARY already scheduled after its start ends it, as
        -- the runtime does.
        WITH legacy AS (
            SELECT 'ORG_UNIT'::text AS kind,
                   h.org_unit_id AS target,
                   CASE WHEN COALESCE(h.attributes->>'status', '') <> 'dissolved'
                         AND h.attributes->>'head_employee_id' ~ '^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$'
                        THEN (h.attributes->>'head_employee_id')::uuid END AS head,
                   COALESCE(entity_try_iso_date(h.attributes->>'head_since'),
                            entity_try_iso_date(h.attributes->>'effective_from'),
                            (h.created_at AT TIME ZONE 'Asia/Seoul')::date) AS since,
                   h.actor_id AS actor
            FROM (SELECT DISTINCT ON (r.org_unit_id) r.org_unit_id, r.attributes, r.created_at, r.actor_id
                  FROM org_unit_revisions r
                  WHERE r.org_id = tenant
                  ORDER BY r.org_unit_id, r.version DESC) h
            UNION ALL
            SELECT 'WORKPLACE', w.id,
                   CASE WHEN w.voided_at IS NULL THEN w.head_employee_id END,
                   COALESCE(w.head_since, (w.created_at AT TIME ZONE 'Asia/Seoul')::date),
                   NULL::uuid
            FROM workplaces w
            WHERE w.org_id = tenant AND w.closed_on IS NULL
        )
        INSERT INTO org_unit_head_appointments (
            org_id, target_kind, target_id, employee_id, head_role, valid_from, valid_to,
            superseded_by, created_by
        )
        SELECT tenant, l.kind, l.target, l.head, 'PRIMARY', l.since, n.valid_from - 1, n.id, l.actor
        FROM legacy l
        JOIN employees e ON e.org_id = tenant AND e.id = l.head
        LEFT JOIN LATERAL (
            SELECT n.id, n.valid_from
            FROM org_unit_head_appointments n
            WHERE n.org_id = tenant AND n.target_kind = l.kind AND n.target_id = l.target
              AND n.head_role = 'PRIMARY' AND n.valid_from > l.since
              AND (n.superseded_by IS NULL
                   OR (SELECT s.valid_from FROM org_unit_head_appointments s
                       WHERE s.org_id = tenant AND s.id = n.superseded_by) > n.valid_from)
            ORDER BY n.valid_from, n.created_at
            LIMIT 1
        ) n ON true
        WHERE l.target <> ALL (touched)
          AND NOT EXISTS (
            SELECT 1
            FROM org_unit_head_appointments a
            LEFT JOIN org_unit_head_appointments s ON s.org_id = tenant AND s.id = a.superseded_by
            WHERE a.org_id = tenant AND a.target_kind = l.kind AND a.target_id = l.target
              AND a.employee_id = l.head AND a.head_role = 'PRIMARY'
              AND a.valid_from <= GREATEST(l.since, today)
              AND (a.valid_to IS NULL OR a.valid_to >= GREATEST(l.since, today))
              AND (a.superseded_by IS NULL OR s.valid_from > GREATEST(l.since, today))
        );
    END LOOP;
    PERFORM set_config('app.current_org', COALESCE(previous_org, ''), true);
END $$;
