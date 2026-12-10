-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

CREATE TABLE org_unit_head_appointments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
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
