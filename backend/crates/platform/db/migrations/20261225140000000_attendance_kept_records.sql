-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- HR's decisions that a day's record stays as it is beside what the person clocked after the close. They change no
-- hours and no record, so a closed month takes them. The newest one of an entry counts, up to the clock event it
-- names: a later one is asked about again.
-- Rollback: the table stays; a binary from before this release never reads it.
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table attendance_kept_records
CREATE TABLE attendance_kept_records (
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    entry_id UUID NOT NULL,
    clocked_at TIMESTAMPTZ NOT NULL,
    keep BOOLEAN NOT NULL,
    left_out_minutes INTEGER CHECK (left_out_minutes >= 0),
    decided_by UUID NOT NULL,
    decided_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (id, org_id),
    FOREIGN KEY (entry_id, org_id) REFERENCES attendance_entries(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (decided_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT
);
CREATE INDEX attendance_kept_records_entry_idx ON attendance_kept_records (org_id, entry_id, decided_at DESC);
ALTER TABLE attendance_kept_records ENABLE ROW LEVEL SECURITY;
ALTER TABLE attendance_kept_records FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON attendance_kept_records
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON attendance_kept_records FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON attendance_kept_records TO console_rt;
CREATE TRIGGER trg_attendance_kept_records_append_only
    BEFORE UPDATE OR DELETE ON attendance_kept_records
    FOR EACH ROW EXECUTE FUNCTION attendance_overtime_immutable();

COMMENT ON TABLE attendance_kept_records IS 'Decisions that a record stays as it is beside clock events made after the close; retain as attendance_entries';
COMMENT ON COLUMN attendance_kept_records.id IS 'pd:none — decision identifier';
COMMENT ON COLUMN attendance_kept_records.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN attendance_kept_records.entry_id IS 'pd:none — the record that stays';
COMMENT ON COLUMN attendance_kept_records.clocked_at IS 'pd:personal — when the last clock event it was decided on was stored';
COMMENT ON COLUMN attendance_kept_records.keep IS 'pd:none — false takes the decision back';
COMMENT ON COLUMN attendance_kept_records.left_out_minutes IS 'pd:personal — minutes clocked outside the record, as shown before the decision';
COMMENT ON COLUMN attendance_kept_records.decided_by IS 'pd:personal — deciding account';
COMMENT ON COLUMN attendance_kept_records.decided_at IS 'pd:none — decision time';
