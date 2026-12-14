-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- Per-employee values for tenant-defined roster custom fields.
SET LOCAL lock_timeout = '2s';

CREATE TABLE roster_field_values (
    org_id          UUID        NOT NULL REFERENCES organizations (id) ON DELETE RESTRICT,
    employee_id     UUID        NOT NULL,
    field_id        UUID        NOT NULL,
    value_text      TEXT        NULL
        CONSTRAINT roster_field_values_text_shape CHECK (value_text IS NULL OR char_length(value_text) <= 2000),
    value_choice_id UUID        NULL,
    updated_by      UUID        NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, employee_id, field_id),
    CONSTRAINT roster_field_values_single_value CHECK (
        NOT (value_text IS NOT NULL AND value_choice_id IS NOT NULL)
    ),
    FOREIGN KEY (employee_id, org_id) REFERENCES employees (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, field_id) REFERENCES roster_field_definitions (org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (updated_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT
);

CREATE INDEX idx_roster_field_values_org_field
    ON roster_field_values (org_id, field_id);

ALTER TABLE roster_field_values ENABLE ROW LEVEL SECURITY;
ALTER TABLE roster_field_values FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON roster_field_values
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON TABLE roster_field_values FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE roster_field_values TO console_rt;

COMMENT ON TABLE roster_field_values IS 'Per-employee values for tenant-defined roster custom fields';
COMMENT ON COLUMN roster_field_values.org_id IS 'pd:none — tenant organization id';
COMMENT ON COLUMN roster_field_values.employee_id IS 'pd:personal — employee record that owns this custom field value';
COMMENT ON COLUMN roster_field_values.field_id IS 'pd:none — roster custom field definition id';
COMMENT ON COLUMN roster_field_values.value_text IS 'pd:personal — entered text, integer, decimal, or ISO date value';
COMMENT ON COLUMN roster_field_values.value_choice_id IS 'pd:personal — selected option id for CHOICE custom fields';
COMMENT ON COLUMN roster_field_values.updated_by IS 'pd:personal — account that last updated this custom field value';
COMMENT ON COLUMN roster_field_values.updated_at IS 'pd:none — timestamp when this custom field value was last updated';
