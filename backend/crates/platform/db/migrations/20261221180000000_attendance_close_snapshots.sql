-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- What a month close froze, per person and day, so payroll reads closed attendance and not a live recompute.
SET LOCAL lock_timeout = '2s';

CREATE TABLE attendance_close_snapshots (
    id            UUID        NOT NULL DEFAULT gen_random_uuid(),
    org_id        UUID        NOT NULL REFERENCES organizations (id) ON DELETE RESTRICT,
    close_id      UUID        NOT NULL,
    month         DATE        NOT NULL CHECK (date_trunc('month', month)::date = month),
    generation    INTEGER     NOT NULL CHECK (generation >= 1),
    rule_version  TEXT        NOT NULL CHECK (rule_version ~ '^[A-Z][A-Z0-9_]{2,63}$'),
    backfill      BOOLEAN     NOT NULL,
    taken_by      UUID        NOT NULL,
    taken_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    superseded_at TIMESTAMPTZ NULL,
    PRIMARY KEY (id, org_id),
    UNIQUE (org_id, close_id, generation),
    FOREIGN KEY (close_id, org_id) REFERENCES attendance_month_closes (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (taken_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    -- One current generation per close.
    CONSTRAINT attendance_close_snapshots_one_current
        EXCLUDE USING btree (org_id WITH =, close_id WITH =) WHERE (superseded_at IS NULL)
);

CREATE TABLE attendance_close_snapshot_days (
    org_id                 UUID    NOT NULL REFERENCES organizations (id) ON DELETE RESTRICT,
    snapshot_id            UUID    NOT NULL,
    employee_id            UUID    NOT NULL,
    work_date              DATE    NOT NULL,
    day_kind               TEXT    NOT NULL CHECK (day_kind ~ '^[A-Z_]{2,40}$'),
    entry_kind             TEXT    NULL CHECK (entry_kind IS NULL OR entry_kind ~ '^[A-Z_]{2,40}$'),
    off_work               TEXT    NULL CHECK (off_work IS NULL OR off_work ~ '^[A-Z_]{2,40}$'),
    scheduled_minutes      INTEGER NOT NULL CHECK (scheduled_minutes >= 0),
    plain                  INTEGER NOT NULL CHECK (plain >= 0),
    night                  INTEGER NOT NULL CHECK (night >= 0),
    overtime               INTEGER NOT NULL CHECK (overtime >= 0),
    overtime_night         INTEGER NOT NULL CHECK (overtime_night >= 0),
    holiday                INTEGER NOT NULL CHECK (holiday >= 0),
    holiday_night          INTEGER NOT NULL CHECK (holiday_night >= 0),
    holiday_overtime       INTEGER NOT NULL CHECK (holiday_overtime >= 0),
    holiday_overtime_night INTEGER NOT NULL CHECK (holiday_overtime_night >= 0),
    late_minutes           INTEGER NOT NULL CHECK (late_minutes >= 0),
    early_minutes          INTEGER NOT NULL CHECK (early_minutes >= 0),
    away_minutes           INTEGER NOT NULL CHECK (away_minutes >= 0),
    excess_open_minutes    INTEGER NOT NULL CHECK (excess_open_minutes >= 0),
    PRIMARY KEY (org_id, snapshot_id, employee_id, work_date),
    FOREIGN KEY (snapshot_id, org_id) REFERENCES attendance_close_snapshots (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (employee_id, org_id) REFERENCES employees (id, org_id) ON DELETE RESTRICT
);
CREATE INDEX attendance_close_snapshot_days_employee_idx
    ON attendance_close_snapshot_days (org_id, employee_id, work_date);

ALTER TABLE attendance_close_snapshots ENABLE ROW LEVEL SECURITY;
ALTER TABLE attendance_close_snapshots FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON attendance_close_snapshots
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
ALTER TABLE attendance_close_snapshot_days ENABLE ROW LEVEL SECURITY;
ALTER TABLE attendance_close_snapshot_days FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON attendance_close_snapshot_days
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

-- Insert-only, except that a newer generation marks the one it replaces.
REVOKE ALL ON TABLE attendance_close_snapshots, attendance_close_snapshot_days FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON TABLE attendance_close_snapshots, attendance_close_snapshot_days TO console_rt;
GRANT UPDATE (superseded_at) ON TABLE attendance_close_snapshots TO console_rt;

COMMENT ON TABLE attendance_close_snapshots IS 'One generation of what an attendance month close froze; a reopened and closed month gets the next';
COMMENT ON COLUMN attendance_close_snapshots.id IS 'pd:none — snapshot id';
COMMENT ON COLUMN attendance_close_snapshots.org_id IS 'pd:none — tenant organization id';
COMMENT ON COLUMN attendance_close_snapshots.close_id IS 'pd:none — the attendance month close it froze';
COMMENT ON COLUMN attendance_close_snapshots.month IS 'pd:none — first day of the closed month';
COMMENT ON COLUMN attendance_close_snapshots.generation IS 'pd:none — 1 at the close, then one more for each later snapshot of that close';
COMMENT ON COLUMN attendance_close_snapshots.rule_version IS 'pd:none — the recognition rule the minutes were classified under';
COMMENT ON COLUMN attendance_close_snapshots.backfill IS 'pd:none — taken after the close, for a month closed before snapshots or reopened since';
COMMENT ON COLUMN attendance_close_snapshots.taken_by IS 'pd:personal — account whose close or payroll step took the snapshot';
COMMENT ON COLUMN attendance_close_snapshots.taken_at IS 'pd:none — when the snapshot was taken';
COMMENT ON COLUMN attendance_close_snapshots.superseded_at IS 'pd:none — when a newer generation replaced it, or the month was reopened';

COMMENT ON TABLE attendance_close_snapshot_days IS 'Closed attendance of one person on one day, in minutes by category';
COMMENT ON COLUMN attendance_close_snapshot_days.org_id IS 'pd:none — tenant organization id';
COMMENT ON COLUMN attendance_close_snapshot_days.snapshot_id IS 'pd:none — snapshot the day belongs to';
COMMENT ON COLUMN attendance_close_snapshot_days.employee_id IS 'pd:personal — employee whose day this is';
COMMENT ON COLUMN attendance_close_snapshot_days.work_date IS 'pd:personal — work date';
COMMENT ON COLUMN attendance_close_snapshot_days.day_kind IS 'pd:personal — planned kind of day (work, rest, holiday, no schedule)';
COMMENT ON COLUMN attendance_close_snapshot_days.entry_kind IS 'pd:personal — kind of the recorded entry, none when nothing was recorded';
COMMENT ON COLUMN attendance_close_snapshot_days.off_work IS 'pd:personal — leave or leave of absence that took the person off work';
COMMENT ON COLUMN attendance_close_snapshot_days.scheduled_minutes IS 'pd:personal — contractual minutes the plan scheduled';
COMMENT ON COLUMN attendance_close_snapshot_days.plain IS 'pd:personal — recognised regular minutes';
COMMENT ON COLUMN attendance_close_snapshot_days.night IS 'pd:personal — recognised regular night minutes';
COMMENT ON COLUMN attendance_close_snapshot_days.overtime IS 'pd:personal — recognised overtime minutes';
COMMENT ON COLUMN attendance_close_snapshot_days.overtime_night IS 'pd:personal — recognised overtime night minutes';
COMMENT ON COLUMN attendance_close_snapshot_days.holiday IS 'pd:personal — recognised holiday minutes within the first 8 hours';
COMMENT ON COLUMN attendance_close_snapshot_days.holiday_night IS 'pd:personal — recognised holiday night minutes within the first 8 hours';
COMMENT ON COLUMN attendance_close_snapshot_days.holiday_overtime IS 'pd:personal — recognised holiday minutes past 8 hours';
COMMENT ON COLUMN attendance_close_snapshot_days.holiday_overtime_night IS 'pd:personal — recognised holiday night minutes past 8 hours';
COMMENT ON COLUMN attendance_close_snapshot_days.late_minutes IS 'pd:personal — contractual minutes missed by arriving late';
COMMENT ON COLUMN attendance_close_snapshot_days.early_minutes IS 'pd:personal — contractual minutes missed by leaving early';
COMMENT ON COLUMN attendance_close_snapshot_days.away_minutes IS 'pd:personal — contractual minutes missed while away';
COMMENT ON COLUMN attendance_close_snapshot_days.excess_open_minutes IS 'pd:personal — minutes outside the schedule that no decision covers';

-- Closed attendance on a payroll line, in exact minutes; the older hour columns keep only imported figures.
ALTER TABLE payroll_draft_lines ADD COLUMN regular_minutes BIGINT NULL CHECK (regular_minutes IS NULL OR (regular_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN overtime_minutes BIGINT NULL CHECK (overtime_minutes IS NULL OR (overtime_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN night_minutes BIGINT NULL CHECK (night_minutes IS NULL OR (night_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN holiday_minutes BIGINT NULL CHECK (holiday_minutes IS NULL OR (holiday_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN holiday_overtime_minutes BIGINT NULL CHECK (holiday_overtime_minutes IS NULL OR (holiday_overtime_minutes >= 0));
ALTER TABLE payroll_draft_lines ADD COLUMN attendance_snapshot_ids UUID[] NULL;
COMMENT ON COLUMN payroll_draft_lines.regular_minutes IS 'pd:personal — closed regular minutes in the attendance period (night included)';
COMMENT ON COLUMN payroll_draft_lines.overtime_minutes IS 'pd:personal — closed overtime minutes in the attendance period (night included)';
COMMENT ON COLUMN payroll_draft_lines.night_minutes IS 'pd:personal — closed night minutes in the attendance period, whatever else they are';
COMMENT ON COLUMN payroll_draft_lines.holiday_minutes IS 'pd:personal — closed holiday minutes within 8 hours a day in the attendance period';
COMMENT ON COLUMN payroll_draft_lines.holiday_overtime_minutes IS 'pd:personal — closed holiday minutes past 8 hours a day in the attendance period';
COMMENT ON COLUMN payroll_draft_lines.attendance_snapshot_ids IS 'pd:none — the attendance close snapshots the minutes came from';
