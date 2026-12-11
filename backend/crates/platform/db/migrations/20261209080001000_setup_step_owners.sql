-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- Designated owner account for each tenant setup checklist step.
SET LOCAL lock_timeout = '2s';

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
