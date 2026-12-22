-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A roster's home address, personal email, note and emergency contact between the preview and the apply, staged
-- apart from the stored row as the mobile phone is (data_import_row_phones): never in raw_row,
-- canonical_row or the dry run. The settle takes each value as it records it, the last settle
-- chunk drops what is left, and an abandoned run's values go at the staged-identity TTL. A
-- binary from before this release never reads or writes the table.
CREATE TABLE data_import_row_facts (
    org_id     UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    run_id     UUID        NOT NULL,
    source_key TEXT        NOT NULL CHECK (btrim(source_key) <> ''),
    field      TEXT        NOT NULL CHECK (field IN ('address', 'personal_email', 'register_note', 'emergency_contacts')),
    value      TEXT        NOT NULL CHECK (char_length(value) BETWEEN 1 AND 2000),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, run_id, source_key, field),
    FOREIGN KEY (run_id, org_id) REFERENCES data_import_runs (id, org_id) ON DELETE CASCADE
);
CREATE INDEX data_import_row_facts_age_idx ON data_import_row_facts (org_id, created_at);

ALTER TABLE data_import_row_facts ENABLE ROW LEVEL SECURITY;
ALTER TABLE data_import_row_facts FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON data_import_row_facts
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL PRIVILEGES ON data_import_row_facts FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, DELETE ON data_import_row_facts TO console_rt;

COMMENT ON TABLE data_import_row_facts IS 'Home address, personal email, note and emergency contact of an import row between preview and apply (never in raw_row)';
COMMENT ON COLUMN data_import_row_facts.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN data_import_row_facts.run_id IS 'pd:none — import run';
COMMENT ON COLUMN data_import_row_facts.source_key IS 'pd:personal — source file, sheet and row of the person';
COMMENT ON COLUMN data_import_row_facts.field IS 'pd:none — which fact: address, personal_email, register_note or emergency_contacts';
COMMENT ON COLUMN data_import_row_facts.value IS 'pd:personal — the fact as the record keeps it (address JSON, email, note, emergency contact JSON)';
COMMENT ON COLUMN data_import_row_facts.created_at IS 'pd:none — when the preview staged it';
