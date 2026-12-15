-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a new append-only table whose triggers hold minutes approvals to declared entries; nothing existing changes.
-- contract-of: 20261214150000000
-- After-work approvals of overtime typed as hours without clock times, in minutes: hours
-- typed as 8h + 2h hold no window to approve, so the approval names the declared entry and
-- the minutes. A table of their own keeps attendance_overtime_approvals windowed for every
-- reader. A later entry for the day leaves an approval of the earlier one unused.
-- Rollback: the table stays; a binary from before this release never reads it.
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table attendance_declared_overtime_approvals
CREATE TABLE attendance_declared_overtime_approvals (
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    employee_id UUID NOT NULL,
    work_date DATE NOT NULL,
    entry_id UUID NOT NULL,
    minutes INTEGER NOT NULL CHECK (minutes BETWEEN 1 AND 1440),
    approver_employee_id UUID NOT NULL,
    reason TEXT NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 2000),
    recorded_by UUID NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    cancels_id UUID,
    idempotency_key TEXT NOT NULL CHECK (char_length(idempotency_key) BETWEEN 16 AND 200),
    request_fingerprint TEXT NOT NULL CHECK (request_fingerprint ~ '^[a-f0-9]{64}$'),
    PRIMARY KEY (id, org_id),
    UNIQUE (org_id, cancels_id),
    UNIQUE (org_id, idempotency_key),
    UNIQUE (id, org_id, employee_id, work_date, entry_id, minutes),
    FOREIGN KEY (employee_id, org_id) REFERENCES employees(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (entry_id, org_id) REFERENCES attendance_entries(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (approver_employee_id, org_id) REFERENCES employees(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (recorded_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    -- A cancellation repeats the approval it cancels, so it names the same day, entry and minutes.
    FOREIGN KEY (cancels_id, org_id, employee_id, work_date, entry_id, minutes)
        REFERENCES attendance_declared_overtime_approvals(id, org_id, employee_id, work_date, entry_id, minutes)
        ON DELETE RESTRICT,
    CHECK (cancels_id IS NULL OR cancels_id <> id)
);
CREATE INDEX attendance_declared_overtime_approvals_day_idx
    ON attendance_declared_overtime_approvals (org_id, employee_id, work_date);
ALTER TABLE attendance_declared_overtime_approvals ENABLE ROW LEVEL SECURITY;
ALTER TABLE attendance_declared_overtime_approvals FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON attendance_declared_overtime_approvals
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON attendance_declared_overtime_approvals FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON attendance_declared_overtime_approvals TO console_rt;

CREATE FUNCTION attendance_declared_overtime_approval_check() RETURNS trigger
LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM attendance_entries
                    WHERE org_id = NEW.org_id AND id = NEW.entry_id AND kind = 'DECLARED'
                      AND employee_id = NEW.employee_id AND work_date = NEW.work_date) THEN
        RAISE EXCEPTION 'a minutes approval names a declared entry of the same day' USING ERRCODE = '23514';
    END IF;
    IF EXISTS (SELECT 1 FROM attendance_declared_overtime_approvals
                WHERE org_id = NEW.org_id AND id = NEW.cancels_id AND cancels_id IS NOT NULL) THEN
        RAISE EXCEPTION 'an overtime cancellation cannot be cancelled' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER trg_attendance_declared_overtime_approvals_check
    BEFORE INSERT ON attendance_declared_overtime_approvals
    FOR EACH ROW EXECUTE FUNCTION attendance_declared_overtime_approval_check();
CREATE TRIGGER trg_attendance_declared_overtime_approvals_append_only
    BEFORE UPDATE OR DELETE ON attendance_declared_overtime_approvals
    FOR EACH ROW EXECUTE FUNCTION attendance_overtime_immutable();

COMMENT ON TABLE attendance_declared_overtime_approvals IS 'Approval evidence in minutes for hours typed without clock times, never a pay gate; retain as attendance_overtime_approvals';
COMMENT ON COLUMN attendance_declared_overtime_approvals.id IS 'pd:none — evidence identifier';
COMMENT ON COLUMN attendance_declared_overtime_approvals.org_id IS 'pd:none — tenant scope';
COMMENT ON COLUMN attendance_declared_overtime_approvals.employee_id IS 'pd:personal — worker';
COMMENT ON COLUMN attendance_declared_overtime_approvals.work_date IS 'pd:personal — local work date';
COMMENT ON COLUMN attendance_declared_overtime_approvals.entry_id IS 'pd:personal — declared entry approved';
COMMENT ON COLUMN attendance_declared_overtime_approvals.minutes IS 'pd:personal — approved overtime minutes';
COMMENT ON COLUMN attendance_declared_overtime_approvals.approver_employee_id IS 'pd:personal — named approver';
COMMENT ON COLUMN attendance_declared_overtime_approvals.reason IS 'pd:personal — recorded explanation of the approval or its cancellation';
COMMENT ON COLUMN attendance_declared_overtime_approvals.recorded_by IS 'pd:personal — recording account';
COMMENT ON COLUMN attendance_declared_overtime_approvals.recorded_at IS 'pd:none — recorded timestamp';
COMMENT ON COLUMN attendance_declared_overtime_approvals.cancels_id IS 'pd:none — original evidence retained by cancellation';
COMMENT ON COLUMN attendance_declared_overtime_approvals.idempotency_key IS 'pd:none — retry identifier';
COMMENT ON COLUMN attendance_declared_overtime_approvals.request_fingerprint IS 'pd:none — replay integrity digest';
