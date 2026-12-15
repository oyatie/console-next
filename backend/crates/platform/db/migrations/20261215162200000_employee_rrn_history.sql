-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A corrected resident registration number leaves a trace: who replaced it, when and why, and the
-- replaced number as its display mask only. A replaced number is often a typo or another person's
-- real number, so nothing that could recover it is kept: no sealed value and no blind index, which
-- with its key would give the rest of the digits back in at most a million tries. A voided
-- person's trace goes with their personal data, as their current number does.
-- The existing trigger that removes a voided person's sealed number (0296) now removes their
-- replaced numbers too; a binary from before this release never writes this table, so the old
-- binary runs unchanged against it.
-- Rollback: restore employee_rrn_destroy_with_pii() as 0296 wrote it (its first DELETE only),
--           then DROP TABLE employee_rrn_history.
CREATE TABLE employee_rrn_history (
    org_id              UUID        NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    id                  UUID        NOT NULL DEFAULT gen_random_uuid(),
    employee_id         UUID        NOT NULL,
    masked              TEXT        NOT NULL CHECK (masked ~ '^[0-9]{6}-[1-8]\*{6}$'),
    source              TEXT        NOT NULL CHECK (source IN ('IMPORT', 'FORM')),
    recorded_by         UUID        NOT NULL,
    recorded_at         TIMESTAMPTZ NOT NULL,
    replaced_by         UUID        NOT NULL,
    replaced_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    reason_code         TEXT        NOT NULL CHECK (char_length(btrim(reason_code)) BETWEEN 1 AND 100),
    note                TEXT        NULL CHECK (note IS NULL OR char_length(note) <= 1000),
    PRIMARY KEY (org_id, id),
    FOREIGN KEY (employee_id, org_id) REFERENCES employees (id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (recorded_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (replaced_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT
);
CREATE INDEX employee_rrn_history_person_idx ON employee_rrn_history (org_id, employee_id, replaced_at);
ALTER TABLE employee_rrn_history ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_rrn_history FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON employee_rrn_history
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON employee_rrn_history FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON employee_rrn_history TO console_rt;

CREATE OR REPLACE FUNCTION employee_rrn_destroy_with_pii() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM employee_rrn r WHERE r.org_id = NEW.org_id AND r.employee_id = NEW.id;
    DELETE FROM employee_rrn_history h WHERE h.org_id = NEW.org_id AND h.employee_id = NEW.id;
    RETURN NEW;
END $$;

COMMENT ON TABLE employee_rrn_history IS 'Each corrected resident registration number: its mask, who replaced it, when and why. Never the sealed value.';
COMMENT ON COLUMN employee_rrn_history.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN employee_rrn_history.id IS 'pd:none — row id';
COMMENT ON COLUMN employee_rrn_history.employee_id IS 'pd:personal — the employee; row is a natural person';
COMMENT ON COLUMN employee_rrn_history.masked IS 'pd:unique-id/rrn — the replaced number with only its first seven digits (birth date and sex digit)';
COMMENT ON COLUMN employee_rrn_history.source IS 'pd:none — how the replaced number was recorded: IMPORT or FORM';
COMMENT ON COLUMN employee_rrn_history.recorded_by IS 'pd:personal — user who recorded the replaced number';
COMMENT ON COLUMN employee_rrn_history.recorded_at IS 'pd:none — when the replaced number was recorded';
COMMENT ON COLUMN employee_rrn_history.replaced_by IS 'pd:personal — user who corrected it';
COMMENT ON COLUMN employee_rrn_history.replaced_at IS 'pd:none — when it was corrected';
COMMENT ON COLUMN employee_rrn_history.reason_code IS 'pd:none — the correction reason code (SETUP_ENTRY during setup)';
COMMENT ON COLUMN employee_rrn_history.note IS 'pd:personal — free-text note given with the correction';
