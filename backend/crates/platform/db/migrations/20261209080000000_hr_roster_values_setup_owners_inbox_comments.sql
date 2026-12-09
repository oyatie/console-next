-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- Per-employee roster custom field values, persisted setup step owners, and append-only action inbox comments.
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

CREATE TABLE tenant_setup_step_owners (
    org_id        UUID        NOT NULL REFERENCES organizations (id) ON DELETE RESTRICT,
    step_key      TEXT        NOT NULL
        CONSTRAINT tenant_setup_step_owners_key_shape CHECK (btrim(step_key) = step_key AND char_length(step_key) BETWEEN 1 AND 64),
    owner_user_id UUID        NOT NULL,
    assigned_by   UUID        NOT NULL,
    assigned_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, step_key),
    FOREIGN KEY (owner_user_id, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (assigned_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT
);

ALTER TABLE tenant_setup_step_owners ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_setup_step_owners FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON tenant_setup_step_owners
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON TABLE tenant_setup_step_owners FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE tenant_setup_step_owners TO console_rt;

COMMENT ON TABLE tenant_setup_step_owners IS 'Designated owner account for each tenant setup checklist step';
COMMENT ON COLUMN tenant_setup_step_owners.org_id IS 'pd:none — tenant organization id';
COMMENT ON COLUMN tenant_setup_step_owners.step_key IS 'pd:none — setup checklist step key';
COMMENT ON COLUMN tenant_setup_step_owners.owner_user_id IS 'pd:personal — account assigned to own this setup step';
COMMENT ON COLUMN tenant_setup_step_owners.assigned_by IS 'pd:personal — account that assigned this setup step owner';
COMMENT ON COLUMN tenant_setup_step_owners.assigned_at IS 'pd:none — timestamp when the setup step owner was assigned';

CREATE TABLE action_inbox_comments (
    id         UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id     UUID        NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    item_id    TEXT        NOT NULL
        CONSTRAINT action_inbox_comments_item_id_shape CHECK (char_length(item_id) BETWEEN 3 AND 200),
    author_id  UUID        NOT NULL,
    body       TEXT        NOT NULL
        CONSTRAINT action_inbox_comments_body_shape CHECK (btrim(body) <> '' AND char_length(body) <= 2000),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_action_inbox_comments_org_item
    ON action_inbox_comments (org_id, item_id, created_at ASC, id ASC);

ALTER TABLE action_inbox_comments ENABLE ROW LEVEL SECURITY;
ALTER TABLE action_inbox_comments FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON action_inbox_comments
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON TABLE action_inbox_comments FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON TABLE action_inbox_comments TO console_rt;

COMMENT ON TABLE action_inbox_comments IS 'Append-only comments attached to action inbox items within a tenant';
COMMENT ON COLUMN action_inbox_comments.id IS 'pd:none — primary key of the inbox comment';
COMMENT ON COLUMN action_inbox_comments.org_id IS 'pd:none — tenant organization id';
COMMENT ON COLUMN action_inbox_comments.item_id IS 'pd:personal — action inbox item identifier the comment belongs to';
COMMENT ON COLUMN action_inbox_comments.author_id IS 'pd:personal — account that authored this comment';
COMMENT ON COLUMN action_inbox_comments.body IS 'pd:personal — free-text comment body written by the author';
COMMENT ON COLUMN action_inbox_comments.created_at IS 'pd:none — timestamp when the comment was created';
