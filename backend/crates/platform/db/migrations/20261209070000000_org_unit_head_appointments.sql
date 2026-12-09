-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Create org_unit_head_appointments table with RLS and backfill active primary heads.
-- contract-of: 20261127030000000
-- migration-backfill: Seed active primary head appointments from current org_unit_revisions and workplaces.
SET LOCAL lock_timeout = '2s';

CREATE TABLE org_unit_head_appointments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    target_kind TEXT NOT NULL CHECK (target_kind IN ('ORG_UNIT', 'WORKPLACE')),
    target_id UUID NOT NULL,
    employee_id UUID NOT NULL,
    head_role TEXT NOT NULL CHECK (head_role IN ('PRIMARY', 'CO_HEAD', 'ACTING')),
    valid_from DATE NOT NULL,
    valid_to DATE NULL,
    acting_for_appointment_id UUID NULL REFERENCES org_unit_head_appointments(id) ON DELETE SET NULL,
    superseded_by UUID NULL REFERENCES org_unit_head_appointments(id) ON DELETE SET NULL,
    note TEXT NULL,
    created_by UUID NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (org_id, id),
    FOREIGN KEY (employee_id, org_id) REFERENCES employees(id, org_id) ON DELETE RESTRICT,
    CHECK (valid_to IS NULL OR valid_to >= valid_from),
    CHECK (head_role <> 'ACTING' OR valid_to IS NOT NULL)
);

CREATE INDEX idx_org_unit_head_appointments_target
    ON org_unit_head_appointments (org_id, target_kind, target_id, valid_from, valid_to);

CREATE INDEX idx_org_unit_head_appointments_employee
    ON org_unit_head_appointments (org_id, employee_id);

ALTER TABLE org_unit_head_appointments ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_unit_head_appointments FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON org_unit_head_appointments
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON org_unit_head_appointments FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON org_unit_head_appointments TO console_rt;
GRANT UPDATE (valid_to, superseded_by) ON org_unit_head_appointments TO console_rt;

COMMENT ON TABLE org_unit_head_appointments IS 'Dated leadership appointments (primary, co-head, acting) and history for org units and workplaces';
COMMENT ON COLUMN org_unit_head_appointments.id IS 'pd:none — unique identifier of the head appointment record';
COMMENT ON COLUMN org_unit_head_appointments.org_id IS 'pd:none — tenant organization boundary';
COMMENT ON COLUMN org_unit_head_appointments.target_kind IS 'pd:none — target scope kind (ORG_UNIT or WORKPLACE)';
COMMENT ON COLUMN org_unit_head_appointments.target_id IS 'pd:none — referenced org unit or workplace identifier';
COMMENT ON COLUMN org_unit_head_appointments.employee_id IS 'pd:personal — employee appointed to the leadership role';
COMMENT ON COLUMN org_unit_head_appointments.head_role IS 'pd:none — appointment role classification (PRIMARY, CO_HEAD, or ACTING)';
COMMENT ON COLUMN org_unit_head_appointments.valid_from IS 'pd:none — inclusive KST calendar start date of the appointment';
COMMENT ON COLUMN org_unit_head_appointments.valid_to IS 'pd:none — inclusive KST calendar end date of the appointment; NULL when open-ended';
COMMENT ON COLUMN org_unit_head_appointments.acting_for_appointment_id IS 'pd:none — primary or co-head appointment covered by an acting appointment';
COMMENT ON COLUMN org_unit_head_appointments.superseded_by IS 'pd:none — replacement appointment that superseded this record';
COMMENT ON COLUMN org_unit_head_appointments.note IS 'pd:personal — optional administrative note describing the appointment context';
COMMENT ON COLUMN org_unit_head_appointments.created_by IS 'pd:personal — actor user who recorded the appointment';
COMMENT ON COLUMN org_unit_head_appointments.created_at IS 'pd:none — UTC timestamp when the appointment record was created';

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
